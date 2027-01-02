# A model for each warning

For each warning of `taktsim describe validate` that is about a model: `<type>.yaml` causes it, and
nothing else, and `<type>.mended.yaml` is the same model without the cause. `view.rs` and
`viewer/scripts/follow.ts` take the types from `describe`, so a new warning needs a pair here.
