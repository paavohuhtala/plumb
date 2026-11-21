# Visual style: Pearl

PlumbEd, Plumb Launcher and every mockup share one visual style, **Pearl**: frosted pearl plastic with soft bevels, "VS Code meets The Sims 2's light blue UI". The reference is Direction 3 in [`design/mockups/01-visual-directions.html`](../design/mockups/01-visual-directions.html); later mockups share its styles. For how screens are designed and worded, see the `ui-design` and `ui-copy` skills.

## Palette and type

- **Accent**: tangerine, for the primary action, selection and focus.
- **Live state**: lime, for things running or connected now (game running, deployed, connected).
- **Status**: green for done, red for errors, amber for warnings, each also carried by an icon.
- **Brand blue** (`--brand-ed`): the "Ed" of the PlumbEd wordmark, for brand marks only, never for status, links or code.
- **Dark mode**: midnight plum, the same roles with lighter tones.
- **Type**: Figtree for the UI, Unbounded for small uppercase section labels, Martian Mono for code, keys and paths.

The values live in [`web/src/styles/tokens.css`](../web/src/styles/tokens.css), the single source for the app; mockups copy the same custom properties. Components take colours, radii, shadows and sizes from tokens, never literals.

## Surfaces

- Panels are frosted layers with a soft top highlight and a faint shadow; controls have a slight bevel.
- Hierarchy comes from layout, spacing and weight, so borders stay light and few.
- Rows, tables and trees are compact, in the density of an IDE.

## Marks and separators

- Separate items with layout, lines or icons. Text runs never use middle dots as separators.
- Tags, pills and chips are rare. A count in a small pill (a panel tab's reference count) is the standard exception. Before adding a tag, try plain text, a column or position.
- Status reads from an icon plus its colour, never colour alone.
