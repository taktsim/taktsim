// Writes src/generated/model.ts from the JSON Schema of the model format. Never edit that file by hand.
// `--check` fails instead if the committed file is not what the schema gives.
import { readFileSync, writeFileSync } from 'node:fs';

interface Schema {
  readonly [keyword: string]: unknown;
  readonly $defs?: Readonly<Record<string, Schema>>;
  readonly $ref?: string;
  readonly additionalProperties?: boolean | Schema;
  readonly const?: unknown;
  readonly description?: string;
  readonly enum?: readonly unknown[];
  readonly items?: Schema;
  readonly minItems?: number;
  readonly oneOf?: readonly Schema[];
  readonly anyOf?: readonly Schema[];
  readonly properties?: Readonly<Record<string, Schema>>;
  readonly required?: readonly string[];
  readonly type?: string;
}

/** What only narrows a value, in a way that a type here does not say. The loader has checked it. */
const NARROWS = new Set(
  '$schema title examples pattern maxLength minimum maximum exclusiveMinimum uniqueItems maxItems minProperties propertyNames if then not allOf'.split(
    ' ',
  ),
);
/** What a type here says. Anything else stops the script, so that nothing new in the schema is passed over. */
const SAID = new Set(
  '$defs $ref additionalProperties const description enum items minItems oneOf anyOf properties required type'.split(
    ' ',
  ),
);

const comment = (text: string | undefined, indent: string): string =>
  text === undefined ? '' : `${indent}/** ${text.replaceAll('*/', '* /').replaceAll('\n', `\n${indent} * `)} */\n`;

function typeOf(schema: Schema, indent = ''): string {
  for (const keyword of Object.keys(schema))
    if (!NARROWS.has(keyword) && !SAID.has(keyword)) throw new Error(`the schema has a new keyword: ${keyword}`);
  if (schema.$ref !== undefined) return schema.$ref.replace('#/$defs/', '');
  if (schema.const !== undefined) return JSON.stringify(schema.const);
  if (schema.enum !== undefined) return schema.enum.map((one) => JSON.stringify(one)).join(' | ');
  // Beside properties, a choice only says which of them go together.
  const choice = schema.properties === undefined ? (schema.oneOf ?? schema.anyOf) : undefined;
  if (choice !== undefined) return [...new Set(choice.map((one) => typeOf(one, indent)))].join(' | ');
  switch (schema.type) {
    case 'string':
    case 'boolean':
      return schema.type;
    case 'integer':
    case 'number':
      return 'number';
    case 'array': {
      const item = `(${typeOf(schema.items ?? {}, indent)})`;
      const least = Array.from({ length: schema.minItems ?? 0 }, () => item);
      return least.length === 0 ? `${item}[]` : `[${[...least, `...${item}[]`].join(', ')}]`;
    }
    case 'object':
      return objectOf(schema, indent);
    case undefined:
      return 'unknown';
    default:
      throw new Error(`the schema has a new type: ${schema.type}`);
  }
}

function objectOf(schema: Schema, indent: string): string {
  const { properties = {}, required = [], additionalProperties: others } = schema;
  const inner = `${indent}  `;
  const fields = Object.entries(properties).map(([name, one]) => {
    const key = /^[A-Za-z_]\w*$/.test(name) ? name : JSON.stringify(name);
    return `${comment(one.description, inner)}${inner}${key}${required.includes(name) ? '' : '?'}: ${typeOf(one, inner)};\n`;
  });
  if (others !== false && others !== undefined) {
    if (fields.length > 0) throw new Error('an object with named and with other properties');
    fields.push(`${inner}[name: string]: ${others === true ? 'unknown' : typeOf(others, inner)};\n`);
  }
  return `{\n${fields.join('')}${indent}}`;
}

const schema = JSON.parse(readFileSync(new URL('../../schemas/model/1.0.json', import.meta.url), 'utf8')) as Schema;
const text = [
  '// Generated from schemas/model/1.0.json by `npm run types`. Do not edit.\n',
  ...Object.entries({ ...schema.$defs, ModelDocument: schema }).map(
    ([name, one]) => `${comment(one.description, '')}export type ${name} = ${typeOf(one)};\n`,
  ),
].join('\n');

const target = new URL('../src/generated/model.ts', import.meta.url);
if (process.argv.includes('--check')) {
  if (readFileSync(target, 'utf8') !== text) {
    console.error('src/generated/model.ts is not what the schema gives: run `npm run types` and commit it');
    process.exit(1);
  }
} else {
  writeFileSync(target, text);
}
