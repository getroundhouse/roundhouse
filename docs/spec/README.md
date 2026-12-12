# Design tables and screens

This folder holds only what the design system and galleries still read here, until the design work moves them:

| Path | What it holds |
|---|---|
| `components.md` | The design system's components, whose tables `look`'s tests read |
| `screens/` | Approved gallery images for desktop and iPhone (`screens/phone/`), and of what ready boards frame (`screens/boards/`), kept in Git LFS |

Product documentation lives in `docs/guide/`, and detailed behaviour lives in tests, as `docs/decisions/guide-is-the-product-doc.md` says.

## Gallery screens

The app draws every screen from made-up data, and the gallery tests compare each drawing against its image in `screens/`. A picture matches pixel for pixel, so a visual change fails the gallery until `ROUNDHOUSE_UPDATE_SCREENS=1` accepts it. What a ready board frames is held to its image in `screens/boards/` the same way, as `docs/reference/boards.md` says. Screens are designed and confirmed through `docs/standards/design.md`.
