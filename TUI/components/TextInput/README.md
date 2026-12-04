# TextInput

A single-line input: a `> ` prompt in `highlight`, then the value on the grid.

- Provide: `value`, `placeholder`, optional `prompt`, `cols` (width of the value area).
- With `onChange` it renders a real `<input>` with a `success` caret (block-shaped where the browser supports `caret-shape`).
- Without `onChange` it is a static rendering; `focused` draws the block cursor after the value, or on the first letter of the placeholder.
- Do pair it with a `Field` for its title and focus rail.
- Don't draw a box around it. The prompt is the affordance.

Reference: Bubbles `textinput` and Huh's input (cursor `#02BF87`, prompt `#F780E2`).

Motion: the drawn cursor blinks with a soft fade (`duration-blink`) instead of a hard on/off.
