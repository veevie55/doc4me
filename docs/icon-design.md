# Icon design

The UI draws icons in Rust in [`crates/ui-egui/src/icons.rs`](../crates/ui-egui/src/icons.rs).
Tabler-derived outlines retain their MIT attribution and full notice in
[`licenses/LICENSE-tabler.txt`](../licenses/LICENSE-tabler.txt); original Doc4Me drawings are
identified in [`ATTRIBUTION.md`](../ATTRIBUTION.md).

Keep application icons and in-UI symbols separate: application assets live under
[`assets/app-icon/`](../assets/app-icon/), while ribbon and menu symbols are painted at the
requested size by the UI. Do not copy artwork from other products. Any new non-code asset needs an
author, source and licence entry in `ATTRIBUTION.md`.
