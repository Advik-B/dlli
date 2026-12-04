# Skeleton

Holds the layout while content loads: runs of `░` in `fg-faint`, with a six-column band of `fg-muted` sweeping across every bar together.

- Provide: `variant` (`text`, `block` or `cell`); for `text`, `lines` and `cols` (the last of several lines is 60% wide); for `block`, `cols` and `rows`; for `cell`, `count`, and optionally `icon`, `description` (default true) and `value` (default true), so it matches the Cells it stands in for. Optionally `label` (read out to screen readers), `still`, `className`, `style`.
- Mark the loading region with `aria-busy="true"`. The bars are hidden from screen readers; give one Skeleton a `label` such as "Loading messages".
- The sweep is one of the few loops the system allows, because it carries information, like Spinner. Under reduced motion it stops and the shade stays.
- When content arrives, swap the Skeleton for the content and let it `Stagger` in.
- Do match the shape that is coming: cell skeletons in a CellGroup, text lines under a heading.
- Don't mix a Skeleton and a Spinner in one region, or leave a Skeleton up after an error: show the error.
