//! Evaluation of type-checked conditions (ADR-0015, "Evaluation").
//!
//! Evaluation is total: once a condition has type-checked, evaluating it
//! cannot fail for any input values of the declared types. Exact types
//! (int, duration, count) are computed in `i128`, and the checker has
//! proven at load time that no intermediate result leaves that range, so
//! there is no run-time overflow. Number, rate and ratio arithmetic is IEEE
//! 754 binary64 (identical on every platform): it cannot fail either; a
//! result too large becomes infinite, and a comparison involving NaN is
//! false. The only errors are values that do not match their declared
//! types.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use taktsim_units::{Count, Rate, Ratio, SimDuration};

use super::ast::{ComponentId, Expr, Ident, Path};
use super::ir::{
    BoolIr, CountD, EqOp, ExactIr, FloatIr, IntD, NumberD, OrdOp, RateD, RatioD, TextIr, TimeD,
};
use super::print::write_call;
use super::types::{Dimension, Type};

/// Something an expression reads from its environment: a path or a call.
///
/// It carries its canonical source text (`unit.priority`,
/// `throughput(sink)`), computed once, which is also its
/// [`Display`](fmt::Display) text and the key a map of values uses.
///
/// ```
/// use taktsim_model::expr::{Input, InputKind, Path};
///
/// let input = Input::path(Path::parse("unit.priority").unwrap());
/// assert_eq!(input.as_str(), "unit.priority");
/// assert!(matches!(input.kind(), InputKind::Path(_)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Input {
    text: String,
    kind: InputKind,
}

/// What an [`Input`] reads.
///
/// ```
/// use taktsim_model::expr::{ComponentId, Ident, Input, InputKind};
///
/// let wip = Input::call(Ident::new("wip").unwrap(), vec![ComponentId::new("buf1").unwrap()]);
/// let InputKind::Call { function, args } = wip.kind() else { unreachable!() };
/// assert_eq!((function.as_str(), args.len()), ("wip", 1));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputKind {
    /// A path, e.g. `variant`.
    Path(Path),
    /// A built-in call, e.g. `throughput(sink)`.
    Call {
        /// The function.
        function: Ident,
        /// Its component ids.
        args: Vec<ComponentId>,
    },
}

impl Input {
    /// The path `path`.
    ///
    /// ```
    /// use taktsim_model::expr::{Input, Path};
    ///
    /// assert_eq!(Input::path(Path::parse("variant").unwrap()).to_string(), "variant");
    /// ```
    #[must_use]
    pub fn path(path: Path) -> Self {
        Self {
            text: path.to_string(),
            kind: InputKind::Path(path),
        }
    }

    /// The call of `function` on `args`.
    ///
    /// ```
    /// use taktsim_model::expr::{ComponentId, Ident, Input};
    ///
    /// let args = vec![ComponentId::new("cut").unwrap(), ComponentId::new("weld-1").unwrap()];
    /// let input = Input::call(Ident::new("state_shares").unwrap(), args);
    /// assert_eq!(input.as_str(), "state_shares(cut, weld-1)");
    /// ```
    #[must_use]
    pub fn call(function: Ident, args: Vec<ComponentId>) -> Self {
        let mut text = String::new();
        // Writing to a String cannot fail.
        let _ = write_call(&mut text, &function, &args);
        Self {
            text,
            kind: InputKind::Call { function, args },
        }
    }

    /// The canonical source text.
    ///
    /// ```
    /// use taktsim_model::expr::{Input, Path};
    ///
    /// assert_eq!(Input::path(Path::parse("unit.age").unwrap()).as_str(), "unit.age");
    /// ```
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// What the input reads.
    ///
    /// ```
    /// use taktsim_model::expr::{Input, InputKind, Path};
    ///
    /// let input = Input::path(Path::parse("unit.age").unwrap());
    /// assert!(matches!(input.kind(), InputKind::Path(p) if p.segments().len() == 2));
    /// ```
    #[must_use]
    pub const fn kind(&self) -> &InputKind {
        &self.kind
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

/// The value of an input.
///
/// ```
/// use taktsim_model::expr::Value;
///
/// let v = Value::Time("90min".parse()?);
/// assert_eq!(v.kind(), "duration");
/// # Ok::<(), taktsim_units::UnitError>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'a> {
    /// For type `bool`.
    Bool(bool),
    /// For type `int`.
    Int(i64),
    /// For type `number`; must be finite.
    Number(f64),
    /// For a duration.
    Time(SimDuration),
    /// For a count.
    Count(Count),
    /// For a rate.
    Rate(Rate),
    /// For a ratio.
    Ratio(Ratio),
    /// For a string or an enum; for an enum, one of its values.
    Text(&'a str),
}

impl Value<'_> {
    /// The name of the value's kind, for error messages.
    ///
    /// ```
    /// use taktsim_model::expr::Value;
    ///
    /// assert_eq!(Value::Text("premium").kind(), "text");
    /// ```
    #[must_use]
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Bool(_) => "bool",
            Self::Int(_) => "int",
            Self::Number(_) => "number",
            Self::Time(_) => "duration",
            Self::Count(_) => "count",
            Self::Rate(_) => "rate",
            Self::Ratio(_) => "ratio",
            Self::Text(_) => "text",
        }
    }
}

/// Supplies the values of inputs during evaluation.
///
/// A map from each input's canonical text (`variant`, `wip(buf1)`) to its
/// value implements it; a lookup borrows the input's text, so it does not
/// allocate.
///
/// ```
/// use std::collections::BTreeMap;
/// use taktsim_model::expr::{Input, Path, Value, Values};
///
/// let values = BTreeMap::from([("variant".to_owned(), Value::Text("premium"))]);
/// let input = Input::path(Path::parse("variant").unwrap());
/// assert_eq!(values.value(&input), Some(Value::Text("premium")));
/// ```
pub trait Values {
    /// The value of `input`, or `None` if there is none.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use taktsim_model::expr::{Input, Path, Value, Values};
    ///
    /// let empty: BTreeMap<String, Value<'_>> = BTreeMap::new();
    /// assert_eq!(empty.value(&Input::path(Path::parse("x").unwrap())), None);
    /// ```
    fn value(&self, input: &Input) -> Option<Value<'_>>;
}

impl Values for BTreeMap<String, Value<'_>> {
    fn value(&self, input: &Input) -> Option<Value<'_>> {
        self.get(input.as_str()).copied()
    }
}

/// Input values that do not match the types the condition was checked
/// against. A valid environment never produces one.
///
/// ```
/// use std::collections::BTreeMap;
/// use taktsim_model::expr::{EvalError, Type, TypeEnv, Value, condition};
///
/// let env = TypeEnv::new().with_path("unit.priority", Type::Int)?;
/// let cond = condition("unit.priority > 2", &env)?;
/// let values = BTreeMap::from([("unit.priority".to_owned(), Value::Number(3.0))]);
/// let err = cond.eval(&values).unwrap_err();
/// assert!(matches!(err, EvalError::WrongType { .. }));
/// assert_eq!(err.to_string(), "`unit.priority` is a number, but the condition needs an int");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum EvalError {
    /// No value was supplied.
    #[error("no value for `{input}`; supply a value of type {expected}")]
    Missing {
        /// The input.
        input: Input,
        /// Its declared type.
        expected: Type,
    },
    /// A value of another type than declared.
    #[error(
        "`{input}` is {}, but the condition needs {}",
        Article(found),
        Article(expected)
    )]
    WrongType {
        /// The input.
        input: Input,
        /// Its declared type.
        expected: Type,
        /// The kind of value supplied.
        found: &'static str,
    },
    /// A `number` that is NaN or infinite.
    #[error("`{input}` is {value}, which is not a finite number; supply a finite one, e.g. 2.5")]
    NotFinite {
        /// The input.
        input: Input,
        /// The value supplied.
        value: f64,
    },
    /// An enum value outside its enumeration.
    #[error("`{input}` is '{value}', which is not one of its values: {}", allowed.join(", "))]
    NotAllowed {
        /// The input.
        input: Input,
        /// The value supplied.
        value: String,
        /// The allowed values.
        allowed: Vec<String>,
    },
}

/// `a <word>` or `an <word>`.
struct Article<T>(T);

impl<T: fmt::Display> fmt::Display for Article<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self.0.to_string();
        let vowel = text.starts_with(['a', 'e', 'i', 'o', 'u']);
        write!(f, "{} {text}", if vowel { "an" } else { "a" })
    }
}

/// A type-checked expression of type `bool`, ready to evaluate: an edge
/// condition or, later, a constraint.
///
/// ```
/// use std::collections::BTreeMap;
/// use taktsim_model::expr::{Type, TypeEnv, Value, condition};
///
/// let env = TypeEnv::new()
///     .with_enum("variant", ["basic", "premium"])?
///     .with_path("variant", Type::Enum("variant".into()))?;
/// let cond = condition("variant == 'premium'", &env)?;
/// let premium = BTreeMap::from([("variant".to_owned(), Value::Text("premium"))]);
/// let basic = BTreeMap::from([("variant".to_owned(), Value::Text("basic"))]);
/// assert!(cond.eval(&premium)?);
/// assert!(!cond.eval(&basic)?);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct Condition {
    pub(crate) expr: Expr,
    pub(crate) inputs: BTreeMap<Input, Type>,
    pub(crate) ir: BoolIr,
}

impl Condition {
    /// The syntax tree the condition was checked from.
    ///
    /// ```
    /// use taktsim_model::expr::{TypeEnv, condition};
    ///
    /// let cond = condition("1 < 2", &TypeEnv::new())?;
    /// assert_eq!(cond.expr().to_string(), "1 < 2");
    /// # Ok::<(), taktsim_model::expr::ExprError>(())
    /// ```
    #[must_use]
    pub const fn expr(&self) -> &Expr {
        &self.expr
    }

    /// Every input the condition reads, with its declared type.
    ///
    /// ```
    /// use taktsim_model::expr::{Type, TypeEnv, condition};
    ///
    /// let env = TypeEnv::new().with_path("unit.priority", Type::Int)?;
    /// let cond = condition("unit.priority > 2 or unit.priority < 0", &env)?;
    /// assert_eq!(cond.inputs().len(), 1);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn inputs(&self) -> &BTreeMap<Input, Type> {
        &self.inputs
    }

    /// Evaluates the condition. Every input is read, whatever the result,
    /// so a missing or ill-typed value is always reported.
    ///
    /// # Errors
    ///
    /// An [`EvalError`] if `values` lacks an input or gives one a value of
    /// another type; never for a valid environment.
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use taktsim_model::expr::{Dimension, Type, TypeEnv, Value, condition};
    ///
    /// let env = TypeEnv::new()
    ///     .with_path("unit.waited", Type::Quantity(Dimension::Time))?;
    /// let cond = condition("unit.waited - 1h < 10min", &env)?;
    /// // 30min - 1h is negative, which is fine in an intermediate result.
    /// let values = BTreeMap::from([("unit.waited".to_owned(), Value::Time("30min".parse()?))]);
    /// assert!(cond.eval(&values)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn eval<V: Values + ?Sized>(&self, values: &V) -> Result<bool, EvalError> {
        // Without `KNOWN`, a missing input is an error, so nothing is unknown.
        Ok(Eval::<V, false> { values }.bool(&self.ir)?.unwrap_or(false))
    }

    /// Evaluates the condition in three-valued logic (ADR-0033 §2): an input
    /// `values` does not hold is unknown, not an error. Unknown passes through
    /// arithmetic, unary `-`, every comparison and `in`; `not` of unknown is
    /// unknown; `and` is false if either side is, `or` true if either side is,
    /// and otherwise unknown. `None` is unknown. As [`eval`](Self::eval), it
    /// reads every input, whatever the result, so an ill-typed value is
    /// always reported, and the outcome does not depend on the order of
    /// evaluation. A record of a trace lacks fields that another has; a model
    /// supplies every input, so models use `eval`.
    ///
    /// # Errors
    ///
    /// An [`EvalError`] if `values` gives an input a value of another type;
    /// never [`EvalError::Missing`].
    ///
    /// ```
    /// use std::collections::BTreeMap;
    /// use taktsim_model::expr::{Type, TypeEnv, Value, condition};
    ///
    /// let env = TypeEnv::new()
    ///     .with_path("item", Type::Int)?
    ///     .with_enum("kind", ["event", "note"])?
    ///     .with_path("kind", Type::Enum("kind".into()))?;
    /// let note = BTreeMap::from([("kind".to_owned(), Value::Text("note"))]);
    /// // A note has no item: `item == 5` is unknown, so `or` decides on its other side.
    /// assert_eq!(condition("kind == 'note' or item == 5", &env)?.eval_known(&note)?, Some(true));
    /// assert_eq!(condition("kind == 'note' and item == 5", &env)?.eval_known(&note)?, None);
    /// assert_eq!(condition("not (item == 5)", &env)?.eval_known(&note)?, None);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn eval_known<V: Values + ?Sized>(&self, values: &V) -> Result<Option<bool>, EvalError> {
        Eval::<V, true> { values }.bool(&self.ir)
    }
}

/// An exact value of dimension `D`.
struct Exact<D>(i128, PhantomData<D>);

impl<D> Exact<D> {
    const fn new(value: i128) -> Self {
        Self(value, PhantomData)
    }
}

/// A floating-point value of dimension `D`.
struct Float<D>(f64, PhantomData<D>);

impl<D> Float<D> {
    const fn new(value: f64) -> Self {
        Self(value, PhantomData)
    }
}

/// How an exact dimension reads its inputs.
trait ExactDim: Sized {
    fn ty() -> Type;
    fn read(value: Value<'_>) -> Option<Exact<Self>>;
}

impl ExactDim for IntD {
    fn ty() -> Type {
        Type::Int
    }
    fn read(value: Value<'_>) -> Option<Exact<Self>> {
        if let Value::Int(i) = value {
            Some(Exact::new(i.into()))
        } else {
            None
        }
    }
}

impl ExactDim for TimeD {
    fn ty() -> Type {
        Type::Quantity(Dimension::Time)
    }
    fn read(value: Value<'_>) -> Option<Exact<Self>> {
        if let Value::Time(d) = value {
            Some(Exact::new(d.as_nanos().into()))
        } else {
            None
        }
    }
}

impl ExactDim for CountD {
    fn ty() -> Type {
        Type::Quantity(Dimension::Count)
    }
    fn read(value: Value<'_>) -> Option<Exact<Self>> {
        if let Value::Count(c) = value {
            Some(Exact::new(c.get().into()))
        } else {
            None
        }
    }
}

/// How a floating-point dimension reads its inputs.
trait FloatDim: Sized {
    fn ty() -> Type;
    fn read(value: Value<'_>) -> Option<Float<Self>>;
}

impl FloatDim for NumberD {
    fn ty() -> Type {
        Type::Number
    }
    fn read(value: Value<'_>) -> Option<Float<Self>> {
        if let Value::Number(x) = value {
            Some(Float::new(x))
        } else {
            None
        }
    }
}

impl FloatDim for RateD {
    fn ty() -> Type {
        Type::Quantity(Dimension::Rate)
    }
    fn read(value: Value<'_>) -> Option<Float<Self>> {
        if let Value::Rate(r) = value {
            Some(Float::new(r.as_per_second()))
        } else {
            None
        }
    }
}

impl FloatDim for RatioD {
    fn ty() -> Type {
        Type::Quantity(Dimension::Ratio)
    }
    fn read(value: Value<'_>) -> Option<Float<Self>> {
        if let Value::Ratio(r) = value {
            Some(Float::new(r.as_percent()))
        } else {
            None
        }
    }
}

fn ord<T: PartialOrd>(op: OrdOp, a: &T, b: &T) -> bool {
    match op {
        OrdOp::Lt => a < b,
        OrdOp::Le => a <= b,
        OrdOp::Gt => a > b,
        OrdOp::Ge => a >= b,
    }
}

fn eq<T: PartialEq + ?Sized>(op: EqOp, a: &T, b: &T) -> bool {
    match op {
        EqOp::Eq => a == b,
        EqOp::Ne => a != b,
    }
}

/// The evaluator. With `KNOWN`, an input `values` does not hold is unknown
/// (`None`), and unknown passes through every operator except `and`, `or` and
/// `not`, which follow Kleene's three-valued logic (ADR-0033 §2). Without it, a
/// missing input is an error, and no subexpression is ever unknown.
struct Eval<'v, V: ?Sized, const KNOWN: bool> {
    values: &'v V,
}

/// Both values, or unknown if either is.
fn both<A, B>(a: Option<A>, b: Option<B>) -> Option<(A, B)> {
    a.zip(b)
}

/// Whether `a` is in `items`: unknown if `a` or any item is.
fn within<T: PartialEq>(a: Option<T>, items: impl IntoIterator<Item = Option<T>>) -> Option<bool> {
    let mut found = Some(false);
    for item in items {
        found = match (found, &a, item) {
            (Some(found), Some(a), Some(item)) => Some(found || item == *a),
            (None | Some(_), _, _) => None,
        };
    }
    a.and(found)
}

impl<'v, V: Values + ?Sized, const KNOWN: bool> Eval<'v, V, KNOWN> {
    fn lookup(
        &self,
        input: &Input,
        expected: impl FnOnce() -> Type,
    ) -> Result<Option<Value<'v>>, EvalError> {
        match self.values.value(input) {
            Some(value) => Ok(Some(value)),
            None if KNOWN => Ok(None),
            None => Err(EvalError::Missing {
                input: input.clone(),
                expected: expected(),
            }),
        }
    }

    fn wrong_type(input: &Input, expected: Type, found: Value<'_>) -> EvalError {
        EvalError::WrongType {
            input: input.clone(),
            expected,
            found: found.kind(),
        }
    }

    fn bool(&self, e: &BoolIr) -> Result<Option<bool>, EvalError> {
        Ok(match e {
            BoolIr::Const(b) => Some(*b),
            BoolIr::Input(input) => match self.lookup(input, || Type::Bool)? {
                None => None,
                Some(Value::Bool(b)) => Some(b),
                Some(
                    other @ (Value::Int(_)
                    | Value::Number(_)
                    | Value::Time(_)
                    | Value::Count(_)
                    | Value::Rate(_)
                    | Value::Ratio(_)
                    | Value::Text(_)),
                ) => return Err(Self::wrong_type(input, Type::Bool, other)),
            },
            BoolIr::Not(a) => self.bool(a)?.map(|a| !a),
            // Both sides are evaluated, so every input is checked.
            BoolIr::And(a, b) => match (self.bool(a)?, self.bool(b)?) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                (None, _) | (_, None) => None,
            },
            BoolIr::Or(a, b) => match (self.bool(a)?, self.bool(b)?) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                (None, _) | (_, None) => None,
            },
            BoolIr::EqBool(op, a, b) => {
                both(self.bool(a)?, self.bool(b)?).map(|(a, b)| eq(*op, &a, &b))
            }
            BoolIr::EqText(op, a, b) => {
                both(self.text(a)?, self.text(b)?).map(|(a, b)| eq(*op, a, b))
            }
            BoolIr::EqInt(op, a, b) => self.exact2(a, b)?.map(|(a, b)| eq(*op, &a, &b)),
            BoolIr::EqTime(op, a, b) => self.exact2(a, b)?.map(|(a, b)| eq(*op, &a, &b)),
            BoolIr::EqCount(op, a, b) => self.exact2(a, b)?.map(|(a, b)| eq(*op, &a, &b)),
            BoolIr::OrdInt(op, a, b) => self.exact2(a, b)?.map(|(a, b)| ord(*op, &a, &b)),
            BoolIr::OrdTime(op, a, b) => self.exact2(a, b)?.map(|(a, b)| ord(*op, &a, &b)),
            BoolIr::OrdCount(op, a, b) => self.exact2(a, b)?.map(|(a, b)| ord(*op, &a, &b)),
            BoolIr::OrdNumber(op, a, b) => self.float2(a, b)?.map(|(a, b)| ord(*op, &a, &b)),
            BoolIr::OrdRate(op, a, b) => self.float2(a, b)?.map(|(a, b)| ord(*op, &a, &b)),
            BoolIr::OrdRatio(op, a, b) => self.float2(a, b)?.map(|(a, b)| ord(*op, &a, &b)),
            BoolIr::InBool(a, items) => {
                let a = self.bool(a)?;
                let items = items
                    .iter()
                    .map(|item| self.bool(item))
                    .collect::<Result<Vec<_>, _>>()?;
                within(a, items)
            }
            BoolIr::InText(a, items) => {
                let a = self.text(a)?;
                let items = items
                    .iter()
                    .map(|item| self.text(item))
                    .collect::<Result<Vec<_>, _>>()?;
                within(a, items)
            }
            BoolIr::InInt(a, items) => self.exact_in(a, items)?,
            BoolIr::InTime(a, items) => self.exact_in(a, items)?,
            BoolIr::InCount(a, items) => self.exact_in(a, items)?,
        })
    }

    fn exact2<D: ExactDim>(
        &self,
        a: &ExactIr<D>,
        b: &ExactIr<D>,
    ) -> Result<Option<(i128, i128)>, EvalError> {
        Ok(both(self.exact(a)?, self.exact(b)?).map(|(a, b)| (a.0, b.0)))
    }

    fn float2<D: FloatDim>(
        &self,
        a: &FloatIr<D>,
        b: &FloatIr<D>,
    ) -> Result<Option<(f64, f64)>, EvalError> {
        Ok(both(self.float(a)?, self.float(b)?).map(|(a, b)| (a.0, b.0)))
    }

    fn exact_in<D: ExactDim>(
        &self,
        a: &ExactIr<D>,
        items: &[ExactIr<D>],
    ) -> Result<Option<bool>, EvalError> {
        let a = self.exact(a)?.map(|a| a.0);
        let items = items
            .iter()
            .map(|item| Ok(self.exact(item)?.map(|i| i.0)))
            .collect::<Result<Vec<_>, EvalError>>()?;
        Ok(within(a, items))
    }

    /// Exact arithmetic. The checker bounds every intermediate result below
    /// 2^127 in magnitude, so the wrapping operations never wrap.
    fn exact<D: ExactDim>(&self, e: &ExactIr<D>) -> Result<Option<Exact<D>>, EvalError> {
        let value = match e {
            ExactIr::Const(c) => Some(*c),
            ExactIr::Input(input, PhantomData) => match self.lookup(input, D::ty)? {
                None => None,
                Some(value) => Some(
                    D::read(value)
                        .ok_or_else(|| Self::wrong_type(input, D::ty(), value))?
                        .0,
                ),
            },
            ExactIr::Neg(a) => self.exact(a)?.map(|a| a.0.wrapping_neg()),
            ExactIr::Add(a, b) => self.exact2(a, b)?.map(|(a, b)| a.wrapping_add(b)),
            ExactIr::Sub(a, b) => self.exact2(a, b)?.map(|(a, b)| a.wrapping_sub(b)),
            ExactIr::Mul(a, k) => {
                both(self.exact(a)?, self.exact(k)?).map(|(a, k)| a.0.wrapping_mul(k.0))
            }
        };
        Ok(value.map(Exact::new))
    }

    /// IEEE 754 arithmetic, the same on every platform.
    fn float<D: FloatDim>(&self, e: &FloatIr<D>) -> Result<Option<Float<D>>, EvalError> {
        let value = match e {
            FloatIr::Const(c) => Some(*c),
            FloatIr::Input(input, PhantomData) => match self.lookup(input, D::ty)? {
                None => None,
                Some(value) => {
                    let x = D::read(value)
                        .ok_or_else(|| Self::wrong_type(input, D::ty(), value))?
                        .0;
                    if !x.is_finite() {
                        return Err(EvalError::NotFinite {
                            input: input.clone(),
                            value: x,
                        });
                    }
                    Some(x)
                }
            },
            FloatIr::Neg(a) => self.float(a)?.map(|a| -a.0),
            FloatIr::Add(a, b) => self.float2(a, b)?.map(|(a, b)| a + b),
            FloatIr::Sub(a, b) => self.float2(a, b)?.map(|(a, b)| a - b),
            FloatIr::Mul(a, k) => both(self.float(a)?, self.float(k)?).map(|(a, k)| a.0 * k.0),
            FloatIr::Div(a, k) => self.float(a)?.map(|a| a.0 / k),
            FloatIr::PerTime(n, d) => self.exact(n)?.map(|n| {
                // As `Count::per`: parts / seconds. Rounding to the nearest
                // f64 is intended; rates are statistics.
                #[allow(clippy::cast_precision_loss)]
                let parts = n.0 as f64;
                parts / d.as_secs_f64()
            }),
        };
        Ok(value.map(Float::new))
    }

    fn text<'a>(&'a self, e: &'a TextIr) -> Result<Option<&'a str>, EvalError> {
        match e {
            TextIr::Const(s) => Ok(Some(s)),
            TextIr::Input(input, enumeration) => {
                let ty = || {
                    enumeration
                        .as_ref()
                        .map_or(Type::String, |e| Type::Enum(e.name.clone()))
                };
                let Some(value) = self.lookup(input, ty)? else {
                    return Ok(None);
                };
                let Value::Text(text) = value else {
                    return Err(Self::wrong_type(input, ty(), value));
                };
                if let Some(e) = enumeration
                    && !e.values.contains(text)
                {
                    return Err(not_allowed(input, text, &e.values));
                }
                Ok(Some(text))
            }
        }
    }
}

fn not_allowed(
    input: &Input,
    text: &str,
    allowed: &std::collections::BTreeSet<String>,
) -> EvalError {
    EvalError::NotAllowed {
        input: input.clone(),
        value: text.to_owned(),
        allowed: allowed.iter().cloned().collect(),
    }
}
