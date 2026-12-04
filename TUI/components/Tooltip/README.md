# Tooltip

A one-line hint that appears under its target after a short delay: a `bg-raised` run with an `accent` rail. Qt's QToolTip.

- Provide: `text`, one child (the target), optional `delay` (ms, default 450), `placement` (`bottom` default, `top`), `open` to force it.
- It appears on hover and on keyboard focus, and hides on leave, blur or Escape. The target gets `aria-describedby` while it shows.
- Motion: it fades in while dropping three pixels.
- Don't put anything interactive or longer than one line in it.
