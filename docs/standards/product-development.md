# Product development

How a new feature goes from an idea to the product: what's written first, how its design is built, reviewed and decided, and when it's wired into the app. `docs/standards/design.md` says where a design is drawn, how it's checked, and which smaller changes need one.

**The test:** before a new feature is wired into the app, could you point to its guide page and its design, with no choice left open in the design? If you couldn't, those come first.

## From an idea to the product

An agent does the work from the first step. The owner brings the idea, and reviews and decides as below. Each step starts once the one before is settled.

1. **The agent writes the guide page first,** from the owner's idea. The page says what the feature is for and how a person uses it, so writing it settles what's being built, and why, before anything is drawn. `tools/guide/README.md` says how a page is written.
2. **The agent designs the feature,** from the page and whatever else the owner has in mind for it. The design shows where the feature sits in the app as it is, every screen the feature adds or changes, and options wherever there's a real choice. What it shows of the app is built, from made-up data and not wired into the app, as `docs/standards/design.md` says.
3. **The owner reviews the whole design.** A review finds what's wrong or missing anywhere in it, and settles none of its choices. The agent changes the design, and the owner reviews it again.
4. **The owner decides the choices one at a time, the biggest first,** since a big choice can undo a small one. Each is shown with its options side by side, in the screen they're part of. The agent changes the design to the answer before it asks the next.
5. **The design is agreed once the owner has reviewed it and no choice in it is open.** Nothing of the feature is wired into the app before then.
6. **The feature is built from the design.** Move the chosen code out of `on_boards`. Once the owner approves the gallery pictures, wire it into the app.

**The guide page merges with the feature's design, and isn't published until the feature merges.** `tools/guide/README.md` says how a page is kept off the site. Until then, the roadmap lists the feature as designed and not built. The feature's PR publishes the page, changed to match what was built.
