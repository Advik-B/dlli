# MotionScope

Sets how everything inside it moves: `glide` (the default everywhere), `snap` (for a moment worth noticing) or `terminal` (an instant redraw, like a real TTY).

- Provide: `kind` (`glide`, `snap` or `terminal`) and children; optionally `as`, `className`, `style`. Without React, put `data-motion="snap"` on any element.
- The nearest scope wins, so a `glide` scope inside a `snap` one is calm again. Scopes only change CSS variables; they cost nothing.
- `glide`: travel half a row (9px) or four columns for a screen push, `duration-base` on `ease-glide`, 40ms stagger.
- `snap`: travel a full row or eight columns, `duration-slow` on `ease-snap` so arrivals overshoot a touch, 60ms stagger.
- `terminal`: no travel, `duration-instant` on `ease-terminal`; lists print one line per `duration-type`, like output.
- Exits are always faster (`duration-fast`) and never overshoot, in every scope.
- Do use `snap` for one moment per screen: a success, an empty inbox, a first run, a finished upload.
- Don't use `snap` for errors, destructive confirmations, settings, or lists people scan all day; wrap an error inside a `snap` region in `glide`.

Reference: Purrimer's sleepy and playful motion kinds, renamed for this system's easing tokens.
