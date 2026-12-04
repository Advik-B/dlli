/* @ds-bundle: {"format":4,"namespace":"TUI","components":[{"name":"Screen"},{"name":"Text"},{"name":"Typewriter"},{"name":"Box"},{"name":"Dialog"},{"name":"Desktop"},{"name":"Window"},{"name":"Badge"},{"name":"Button"},{"name":"Field"},{"name":"TextInput"},{"name":"TextArea"},{"name":"Select"},{"name":"MultiSelect"},{"name":"List"},{"name":"Table"},{"name":"Tree"},{"name":"Tabs"},{"name":"Spinner"},{"name":"Progress"},{"name":"Paginator"},{"name":"Help"},{"name":"StatusBar"},{"name":"Checkbox"},{"name":"RadioGroup"},{"name":"Switch"},{"name":"ComboBox"},{"name":"SpinBox"},{"name":"Slider"},{"name":"MenuBar"},{"name":"Menu"},{"name":"ContextMenu"},{"name":"Toolbar"},{"name":"Splitter"},{"name":"ScrollArea"},{"name":"Tooltip"},{"name":"TreeView"},{"name":"Calendar"},{"name":"DateEdit"},{"name":"Rule"},{"name":"TabView"},{"name":"ColorPicker"},{"name":"ColorDialog"},{"name":"FileDialog"},{"name":"DockArea"},{"name":"MobileScreen"},{"name":"AppBar"},{"name":"TabBar"},{"name":"Cell"},{"name":"CellGroup"},{"name":"SegmentedControl"},{"name":"Sheet"},{"name":"ActionSheet"},{"name":"Toast"},{"name":"MotionScope"},{"name":"Motion"},{"name":"Presence"},{"name":"Stagger"},{"name":"Swap"},{"name":"ScreenStack"},{"name":"Skeleton"},{"name":"EmptyState"},{"name":"Picker"},{"name":"Chooser"},{"name":"Icon"},{"name":"Kbd"},{"name":"Sparkline"},{"name":"BarChart"},{"name":"LineChart"},{"name":"Heatmap"},{"name":"Gauge"},{"name":"Stat"},{"name":"CodeBlock"},{"name":"Diff"},{"name":"Log"},{"name":"Traceback"},{"name":"Markdown"},{"name":"BlockText"},{"name":"CommandPalette"},{"name":"WhichKey"},{"name":"GridLint"}]} */
(function () {
  "use strict";

  var React = window.React;
  var h = React.createElement;
  var useState = React.useState;
  var useEffect = React.useEffect;
  var useLayoutEffect = React.useLayoutEffect;
  var useRef = React.useRef;
  var CW = 9;
  var CH = 18;

  function cx() {
    var out = [];
    for (var i = 0; i < arguments.length; i++) {
      if (arguments[i]) out.push(arguments[i]);
    }
    return out.join(" ");
  }

  function merge(a, b) {
    var out = {};
    var k;
    for (k in a) if (Object.prototype.hasOwnProperty.call(a, k)) out[k] = a[k];
    for (k in b) if (Object.prototype.hasOwnProperty.call(b, k)) out[k] = b[k];
    return out;
  }

  function cols(n) {
    return n * CW + "px";
  }

  function rows(n) {
    return n * CH + "px";
  }

  function colorValue(c) {
    if (!c) return undefined;
    if (c.charAt(0) === "#" || c.indexOf("(") !== -1) return c;
    return "var(--" + c + ")";
  }

  function repeat(ch, n) {
    return n > 0 ? new Array(n + 1).join(ch) : "";
  }

  function pad(text, width, align) {
    text = String(text == null ? "" : text);
    if (text.length >= width) return text.slice(0, width);
    var gap = width - text.length;
    if (align === "right") return repeat(" ", gap) + text;
    if (align === "center") {
      var left = Math.floor(gap / 2);
      return repeat(" ", left) + text + repeat(" ", gap - left);
    }
    return text + repeat(" ", gap);
  }

  function reducedMotion() {
    return typeof window.matchMedia === "function" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  function clamp(n, lo, hi) {
    return Math.max(lo, Math.min(hi, n));
  }

  // A cursor that the parent may control; otherwise the component keeps its own.
  function useCursor(controlled, initial, count) {
    var state = useState(initial == null ? 0 : initial);
    var value = controlled == null ? state[0] : controlled;
    return [clamp(value, 0, Math.max(0, count - 1)), state[1]];
  }

  // Arrow keys, j/k, Home and End move the cursor; Enter and Space activate.
  function listKeys(count, cursor, setCursor, onMove, onActivate, horizontal) {
    return function (e) {
      var next = cursor;
      var back = horizontal ? ["ArrowLeft", "h"] : ["ArrowUp", "k"];
      var fwd = horizontal ? ["ArrowRight", "l"] : ["ArrowDown", "j"];
      if (back.indexOf(e.key) !== -1) next = cursor - 1;
      else if (fwd.indexOf(e.key) !== -1) next = cursor + 1;
      else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = count - 1;
      else if ((e.key === "Enter" || e.key === " ") && onActivate) {
        e.preventDefault();
        onActivate(cursor);
        return;
      } else return;
      e.preventDefault();
      next = clamp(next, 0, count - 1);
      setCursor(next);
      if (onMove) onMove(next);
    };
  }

  var TONES = {
    fg: "tui-t-fg",
    muted: "tui-t-muted",
    faint: "tui-t-faint",
    accent: "tui-t-accent",
    highlight: "tui-t-highlight",
    "highlight-dim": "tui-t-highlight-dim",
    success: "tui-t-success",
    warning: "tui-t-warning",
    error: "tui-t-error",
    info: "tui-t-info",
    border: "tui-t-border"
  };

  function Screen(props) {
    var p = props.pad || [1, 2];
    var style = merge(
      {
        padding: rows(p[0]) + " " + cols(p[1]),
        width: props.cols ? cols(props.cols + p[1] * 2) : undefined,
        minHeight: props.rows ? rows(props.rows + p[0] * 2) : undefined
      },
      props.style
    );
    return h("div", { className: cx("tui-screen", props.className), style: style }, props.children);
  }

  function Text(props) {
    var size = props.size;
    var sizeCls = size === "fine" ? "tui-size-fine" : size > 1 ? "tui-size-" + Math.min(7, Math.round(size)) : null;
    var cls = cx(
      TONES[props.tone],
      props.bold && "tui-bold",
      props.italic && "tui-italic",
      props.underline && "tui-underline",
      sizeCls,
      props.className
    );
    var style = props.color ? merge({ color: colorValue(props.color) }, props.style) : props.style;
    // Fine text advances 7.2px; its run takes whole columns, like a fractional run in kitty.
    if (size === "fine" && !props.block && typeof props.children === "string") style = merge({ width: cols(Math.ceil(props.children.length * 4 / 5)) }, style);
    if (props.block) return h("div", { className: cx("tui-line", cls), style: style }, props.children);
    return h("span", { className: cls, style: style }, props.children);
  }

  var SCRAMBLE = "!<>-_\\/[]{}=+*^?#abcdefghijklmnopqrstuvwxyz0123456789";

  function Typewriter(props) {
    var text = String(props.text || "");
    var speed = props.speed || 28;
    var mode = props.mode || "type";
    var still = props.still || reducedMotion();
    var state = useState(still ? text.length : 0);
    var shown = state[0];
    var setShown = state[1];
    var tick = useState(0);

    useEffect(
      function () {
        if (still) {
          setShown(text.length);
          return undefined;
        }
        setShown(0);
        var n = 0;
        var timer = null;
        var start = setTimeout(function () {
          timer = setInterval(function () {
            n += 1;
            setShown(n);
            tick[1](function (t) { return t + 1; });
            if (n >= text.length) {
              clearInterval(timer);
              if (props.onDone) props.onDone();
            }
          }, speed);
        }, props.delay || 0);
        return function () {
          clearTimeout(start);
          if (timer) clearInterval(timer);
        };
      },
      [text, speed, still, props.delay]
    );

    var visible;
    if (mode === "scramble") {
      var out = "";
      for (var i = 0; i < text.length; i++) {
        if (i < shown || text.charAt(i) === " ") out += text.charAt(i);
        else if (i < shown + 6) out += SCRAMBLE.charAt(Math.floor(Math.random() * SCRAMBLE.length));
        else out += " ";
      }
      visible = out;
    } else {
      visible = text.slice(0, shown);
    }
    var done = shown >= text.length;
    var cursor = props.cursor === false ? null : props.cursor === "while-typing" && done ? null : h("span", { className: "tui-cursor tui-cursor--blink" }, " ");
    return h(
      props.block ? "div" : "span",
      { className: cx(props.block && "tui-line", TONES[props.tone], props.bold && "tui-bold", props.className), style: props.style, "aria-label": text },
      h("span", { "aria-hidden": true, className: mode === "scramble" && !done ? "tui-typewriter--scramble" : null }, visible),
      cursor
    );
  }

  function Box(props) {
    var variant = props.variant || "normal";
    var sides = props.sides || {};
    var style = {
      "--tui-pad-x": props.padX == null ? 1 : props.padX,
      "--tui-pad-y": props.padY == null ? 0 : props.padY
    };
    if (props.color) style["--tui-frame"] = colorValue(props.color);
    if (props.fill) {
      style["--tui-box-fill"] = colorValue(props.fill);
      style["--tui-box-bg"] = colorValue(props.fill);
    }
    if (props.cols) style.width = cols(props.cols);
    if (props.rows) style.minHeight = rows(props.rows);
    if (props.revealDelay) style["--tui-reveal-delay"] = props.revealDelay + "ms";
    return h(
      "div",
      {
        className: cx(
          "tui-box",
          "tui-box--" + variant,
          props.block && "tui-box--block-display",
          props.reveal && "tui-box--reveal",
          props.elevated && "tui-box--elevated",
          sides.top === false && "tui-box--no-top",
          sides.bottom === false && "tui-box--no-bottom",
          sides.left === false && "tui-box--no-left",
          sides.right === false && "tui-box--no-right",
          props.className
        ),
        style: merge(style, props.style),
        role: props.role,
        "aria-label": props["aria-label"]
      },
      props.title != null
        ? h("span", { className: "tui-box__title", style: { color: colorValue(props.titleColor) } }, props.title)
        : null,
      props.subtitle != null
        ? h("span", { className: "tui-box__subtitle", style: { color: colorValue(props.subtitleColor || props.color) } }, props.subtitle)
        : null,
      props.children
    );
  }

  function Dialog(props) {
    var open = props.open !== false;
    var mounted = useState(open);
    var setMounted = mounted[1];
    var panel = useRef(null);

    useEffect(
      function () {
        if (open) setMounted(true);
        else {
          var t = setTimeout(function () { setMounted(false); }, reducedMotion() ? 0 : 220);
          return function () { clearTimeout(t); };
        }
        return undefined;
      },
      [open]
    );

    useEffect(
      function () {
        if (!open || props.inline) return undefined;
        function onKey(e) {
          if (e.key === "Escape" && props.onClose) props.onClose();
        }
        document.addEventListener("keydown", onKey);
        if (panel.current) {
          var first = panel.current.querySelector("button, input, [tabindex]");
          if (first) first.focus();
        }
        return function () { document.removeEventListener("keydown", onKey); };
      },
      [open, props.inline]
    );

    if (!mounted[0]) return null;
    return h(
      "div",
      {
        className: cx("tui-dialog", props.inline && "tui-dialog--inline", open ? "tui-dialog--open" : "tui-dialog--closing", props.className),
        onMouseDown: function (e) {
          if (e.target === e.currentTarget && props.onClose) props.onClose();
        },
        style: props.style
      },
      h(
        "div",
        { className: "tui-dialog__panel", ref: panel, role: "dialog", "aria-modal": !props.inline, "aria-label": typeof props.title === "string" ? props.title : undefined },
        h(
          Box,
          { variant: props.variant || "rounded", color: props.color || "accent", title: props.title, cols: props.cols, padX: 2, padY: 1, fill: "bg", elevated: true },
          props.children,
          props.actions ? h("div", { className: "tui-dialog__actions" }, props.actions) : null
        )
      )
    );
  }

  function Badge(props) {
    var tone = props.tone && props.tone !== "badge" ? "tui-badge--" + props.tone : null;
    return h("span", { className: cx("tui-badge", tone, props.className), style: props.style }, props.children);
  }

  function Button(props) {
    return h(
      "button",
      {
        type: props.type || "button",
        className: cx("tui-button", props.focused && "tui-button--focused", props.className),
        onClick: props.onClick,
        onFocus: props.onFocus,
        onMouseEnter: props.onMouseEnter,
        disabled: props.disabled,
        style: props.style
      },
      h("span", { className: "tui-button__label" }, props.children)
    );
  }

  function Field(props) {
    return h(
      "div",
      { className: cx("tui-field", props.focused && "tui-field--focused", props.className), style: props.style },
      props.title != null
        ? h(
            "span",
            { className: "tui-field__title" },
            props.title,
            props.error ? h("span", { className: "tui-field__error" }, " *") : null
          )
        : null,
      props.description != null ? h("span", { className: "tui-field__description" }, props.description) : null,
      props.children,
      props.error && typeof props.error === "string"
        ? h("span", { className: "tui-line tui-field__error tui-field__message" }, "* " + props.error)
        : null
    );
  }

  function TextInput(props) {
    var prompt = props.prompt == null ? "> " : props.prompt;
    var width = props.cols || 20;
    var body;
    if (props.onChange) {
      body = h("input", {
        className: "tui-input__field",
        style: { "--tui-cols": width },
        value: props.value || "",
        placeholder: props.placeholder,
        autoFocus: props.autoFocus,
        onChange: function (e) {
          props.onChange(e.target.value, e);
        },
        "aria-label": props.label || props.placeholder
      });
    } else {
      var value = props.value || "";
      var parts = [];
      if (value) parts.push(h("span", { key: "v" }, value));
      if (props.focused) {
        var under = value ? " " : (props.placeholder || " ").charAt(0);
        parts.push(h("span", { key: "c", className: "tui-cursor tui-cursor--blink" }, under));
        if (!value && props.placeholder) {
          parts.push(h("span", { key: "p", className: "tui-input__placeholder" }, props.placeholder.slice(1)));
        }
      } else if (!value && props.placeholder) {
        parts.push(h("span", { key: "p", className: "tui-input__placeholder" }, props.placeholder));
      }
      body = h("span", { style: { width: cols(width), display: "inline-block" } }, parts);
    }
    return h(
      "div",
      { className: cx("tui-input", props.className), style: props.style },
      prompt ? h("span", { className: "tui-input__prompt" }, prompt) : null,
      body
    );
  }

  function TextArea(props) {
    var lines = String(props.value || "").split("\n");
    var height = props.rows || lines.length;
    var cursor = props.cursorLine == null ? lines.length - 1 : props.cursorLine;
    var out = [];
    for (var i = 0; i < height; i++) {
      var isCursor = props.focused && i === cursor;
      var text = i < lines.length ? lines[i] : "";
      out.push(
        h(
          "div",
          { key: i, className: cx("tui-textarea__line", isCursor && "tui-textarea__line--cursor") },
          props.lineNumbers === false ? null : h("span", { className: "tui-textarea__gutter" }, i < lines.length ? String(i + 1) : ""),
          h("span", null, text),
          isCursor ? h("span", { className: "tui-cursor tui-cursor--blink", style: { "--tui-cursor": "var(--fg)" } }, " ") : null
        )
      );
    }
    return h(
      "div",
      {
        className: cx("tui-textarea", props.focused && "tui-textarea--focused", props.className),
        style: merge({ "--tui-cols": props.cols || 40 }, props.style)
      },
      h("span", { className: "tui-textarea__cursorbar", style: { transform: "translateY(" + cursor * CH + "px)", opacity: props.focused ? 1 : 0 } }),
      out
    );
  }

  function optionKey(o, i) {
    return o.value != null ? String(o.value) : String(i);
  }

  // The "> " selector is one glyph that glides between rows.
  function Selector(props) {
    return h(
      "span",
      {
        className: "tui-selector",
        "aria-hidden": true,
        style: { transform: props.pitch ? "translateY(" + props.index * props.pitch + "px)" : "translateY(calc(" + props.index + " * var(--tui-row, " + CH + "px)))", opacity: props.hidden ? 0 : 1 }
      },
      ">"
    );
  }

  function Select(props) {
    var options = props.options || [];
    var initial = Math.max(0, options.findIndex(function (o) { return o.value === props.value; }));
    var c = useCursor(props.cursor, initial, options.length);
    var cursor = c[0];
    var focused = props.focused !== false;
    function choose(i) {
      if (props.onChange) props.onChange(options[i].value);
    }
    return h(
      "div",
      {
        className: cx("tui-options", "tui-options--single", props.className),
        role: "listbox",
        tabIndex: 0,
        onKeyDown: listKeys(options.length, cursor, c[1], props.onCursor, choose),
        style: props.style
      },
      h(Selector, { index: cursor, hidden: !focused }),
      options.map(function (o, i) {
        var atCursor = focused && i === cursor;
        var selected = o.value === props.value;
        return h(
          "div",
          {
            key: optionKey(o, i),
            role: "option",
            "aria-selected": selected,
            className: cx("tui-option", atCursor && "tui-option--cursor", atCursor && selected && "tui-option--selected"),
            onMouseEnter: function () { c[1](i); if (props.onCursor) props.onCursor(i); },
            onClick: function () { c[1](i); choose(i); }
          },
          h("span", { className: "tui-option__gap", "aria-hidden": true }, "  "),
          h("span", { className: "tui-option__label" }, o.label)
        );
      })
    );
  }

  function MultiSelect(props) {
    var options = props.options || [];
    var value = props.value || [];
    var c = useCursor(props.cursor, 0, options.length);
    var cursor = c[0];
    var focused = props.focused !== false;
    function toggle(i) {
      if (!props.onChange) return;
      var v = options[i].value;
      var on = value.indexOf(v) !== -1;
      props.onChange(on ? value.filter(function (x) { return x !== v; }) : value.concat([v]));
    }
    return h(
      "div",
      {
        className: cx("tui-options", props.className),
        role: "listbox",
        tabIndex: 0,
        "aria-multiselectable": true,
        onKeyDown: listKeys(options.length, cursor, c[1], props.onCursor, toggle),
        style: props.style
      },
      h(Selector, { index: cursor, hidden: !focused }),
      options.map(function (o, i) {
        var on = value.indexOf(o.value) !== -1;
        return h(
          "div",
          {
            key: optionKey(o, i),
            role: "option",
            "aria-selected": on,
            className: cx("tui-option", focused && i === cursor && "tui-option--cursor", on && "tui-option--selected"),
            onMouseEnter: function () { c[1](i); },
            onClick: function () { c[1](i); toggle(i); }
          },
          h("span", { className: "tui-option__gap", "aria-hidden": true }, "  "),
          h(
            "span",
            { className: cx("tui-option__mark", on && "tui-option__mark--on"), "aria-hidden": true },
            h("span", { className: "tui-option__check" }, "✓"),
            h("span", { className: "tui-option__bullet" }, "•")
          ),
          h("span", { className: "tui-option__label" }, " " + o.label)
        );
      })
    );
  }

  function readStore(key) {
    try {
      var v = window.localStorage.getItem(key);
      return v === null ? null : v === "1";
    } catch (e) {
      return null;
    }
  }

  function writeStore(key, value) {
    try {
      window.localStorage.setItem(key, value ? "1" : "0");
    } catch (e) {
      return;
    }
  }

  function isTyping(el) {
    if (!el) return false;
    var tag = el.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || el.isContentEditable;
  }

  var NAV_KEYS = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Tab", "j", "k", "h", "l", "Home", "End"];

  // Key help: shown, hidden behind a "? keys" hint, or following the input device in auto mode.
  function Help(props) {
    var toggleKey = props.toggleKey || "?";
    var storageKey = props.persist === false ? null : props.storageKey || "tui-help";
    var initial = useState(function () {
      var stored = storageKey ? readStore(storageKey) : null;
      if (stored !== null) return stored;
      return props.defaultShown !== false;
    });
    var shown = props.shown == null ? initial[0] : props.shown;

    function set(v) {
      if (props.shown == null) initial[1](v);
      if (storageKey && props.auto !== true) writeStore(storageKey, v);
      if (props.onToggle) props.onToggle(v);
    }

    useEffect(
      function () {
        if (props.toggle === false) return undefined;
        function onKey(e) {
          if (e.defaultPrevented || isTyping(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
          if (e.key === toggleKey) {
            set(!shown);
          } else if (props.auto && !shown && NAV_KEYS.indexOf(e.key) !== -1) {
            set(true);
          }
        }
        function onPointer(e) {
          if (props.auto && shown && e.pointerType === "mouse") set(false);
        }
        document.addEventListener("keydown", onKey);
        document.addEventListener("pointerdown", onPointer);
        return function () {
          document.removeEventListener("keydown", onKey);
          document.removeEventListener("pointerdown", onPointer);
        };
      },
      [shown, props.auto, props.toggle, toggleKey]
    );

    var b = props.bindings || [];
    var body;
    if (shown) {
      var out = [];
      b.forEach(function (x, i) {
        if (i) out.push(h("span", { key: "s" + i, className: "tui-help__sep" }, props.separator || " • "));
        out.push(h("span", { key: "k" + i, className: "tui-help__key" }, x.key));
        out.push(h("span", { key: "d" + i, className: "tui-help__desc" }, " " + x.desc));
      });
      if (props.toggle !== false && props.hint !== false) {
        out.push(h("span", { key: "ts", className: "tui-help__sep" }, props.separator || " • "));
        out.push(
          h(
            "button",
            { key: "t", type: "button", className: "tui-help__toggle", onClick: function () { set(false); }, "aria-expanded": true },
            h("span", { className: "tui-help__key" }, toggleKey),
            h("span", { className: "tui-help__desc" }, " hide")
          )
        );
      }
      body = h("span", { key: "on", className: "tui-help__bindings" }, out);
    } else if (props.toggle !== false && props.hint !== false) {
      body = h(
        "button",
        { key: "off", type: "button", className: "tui-help__toggle tui-help__hint", onClick: function () { set(true); }, "aria-expanded": false },
        toggleKey + " keys"
      );
    } else {
      body = null;
    }
    return h("div", { className: cx("tui-help", !shown && "tui-help--hidden", props.className), style: props.style }, body);
  }

  function Paginator(props) {
    var total = props.total || 1;
    var page = props.page || 0;
    if (props.type === "arabic") {
      return h("span", { className: cx("tui-paginator", props.className) }, page + 1 + "/" + total);
    }
    var dots = [];
    for (var i = 0; i < total; i++) {
      dots.push(h("span", { key: i, className: cx("tui-paginator__dot", i === page && "tui-paginator__dot--active"), "aria-hidden": true }, "•"));
    }
    return h("span", { className: cx("tui-paginator", props.className), role: "img", "aria-label": "Page " + (page + 1) + " of " + total }, dots);
  }

  function List(props) {
    var items = props.items || [];
    var c = useCursor(props.selected, props.defaultSelected || 0, items.length);
    var selected = c[0];
    var hasDesc = items.some(function (it) { return it.description != null; });
    var pitch = (hasDesc ? 3 : 2) * CH;
    function pick(i) {
      c[1](i);
      if (props.onSelect) props.onSelect(i);
    }
    return h(
      "div",
      {
        className: cx("tui-list", props.className),
        tabIndex: 0,
        role: "listbox",
        onKeyDown: listKeys(items.length, selected, c[1], props.onSelect, props.onActivate),
        style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style)
      },
      props.title != null ? h("div", { className: "tui-list__titlebar" }, h(Badge, null, props.title)) : null,
      props.status !== false
        ? h("div", { className: "tui-list__status" }, props.status || items.length + " " + (props.noun || "items"))
        : null,
      h(
        "div",
        { className: "tui-list__items" },
        h("span", {
          className: "tui-list__rail",
          "aria-hidden": true,
          style: { height: pitch - CH + "px", transform: "translateY(" + selected * pitch + "px)" }
        }),
        items.map(function (it, i) {
          return h(
            "div",
            {
              key: it.key || i,
              role: "option",
              "aria-selected": i === selected,
              className: cx("tui-list__item", i === selected && "tui-list__item--selected"),
              style: { "--tui-stagger": i },
              onClick: function () { pick(i); }
            },
            h("span", { className: "tui-list__item-title" }, it.title),
            it.description != null ? h("span", { className: "tui-list__item-desc" }, it.description) : null
          );
        })
      ),
      props.pages
        ? h("div", { className: "tui-list__footer" }, h(Paginator, { total: props.pages, page: props.page || 0 }))
        : null,
      props.help ? h("div", { className: "tui-list__footer", style: { marginTop: rows(1) } }, h(Help, merge({ bindings: props.help }, props.helpProps || {}))) : null
    );
  }

  function Table(props) {
    var columns = props.columns || [];
    var data = props.rows || [];
    var grid = props.variant === "grid";
    var selectable = !grid && (props.selectable || props.selected != null);
    var c = useCursor(props.selected, props.defaultSelected || 0, data.length);
    var selected = c[0];
    var widths = columns.map(function (col) { return (col.width || 10) + 2; });
    var template = widths.map(cols).join(" ");
    var plainWidth = widths.reduce(function (a, b) { return a + b; }, 0);
    var cells = [];
    columns.forEach(function (col, j) {
      cells.push(
        h("div", {
          key: "h" + j,
          role: "columnheader",
          className: cx("tui-table__cell", "tui-table__head", !grid && col.align && "tui-table__cell--" + col.align)
        }, pad(col.title, col.width || 10, grid ? "center" : col.align))
      );
    });
    cells.push(h("div", { key: "rule", className: "tui-table__spacer" }));
    data.forEach(function (r, i) {
      columns.forEach(function (col, j) {
        cells.push(
          h("div", {
            key: i + "-" + j,
            role: "cell",
            onClick: selectable
              ? function () {
                  c[1](i);
                  if (props.onSelect) props.onSelect(i);
                }
              : undefined,
            onMouseEnter: selectable && props.hoverSelect ? function () { c[1](i); } : undefined,
            className: cx(
              "tui-table__cell",
              col.align && "tui-table__cell--" + col.align,
              grid && i % 2 === 0 && "tui-table__cell--odd",
              selectable && i === selected && "tui-table__row--selected",
              selectable && "tui-table__cell--selectable"
            )
          }, pad(r[j], col.width || 10, col.align))
        );
      });
    });

    var rules = [];
    var line = 1.5;
    var headRuleTop = (grid ? 2 : 1) * CH + CH / 2 - line / 2;
    if (grid) {
      var totalCols = widths.reduce(function (a, b) { return a + b; }, 0) + widths.length + 1;
      var totalRows = data.length + 4;
      var x = CW / 2 - line / 2;
      var w = (totalCols - 1) * CW + line;
      var top = CH / 2 - line / 2;
      var bottom = (totalRows - 1) * CH + CH / 2 - line / 2;
      rules.push(h("span", { key: "t", className: "tui-table__rule", style: { left: x, top: top, width: w, height: line } }));
      rules.push(h("span", { key: "m", className: "tui-table__rule", style: { left: x, top: headRuleTop, width: w, height: line } }));
      rules.push(h("span", { key: "b", className: "tui-table__rule", style: { left: x, top: bottom, width: w, height: line } }));
      var at = 0;
      for (var k = 0; k <= widths.length; k++) {
        rules.push(
          h("span", {
            key: "v" + k,
            className: "tui-table__rule",
            style: { left: at * CW + x, top: top, width: line, height: bottom - top + line }
          })
        );
        if (k < widths.length) at += widths[k] + 1;
      }
    } else {
      rules.push(h("span", { key: "m", className: "tui-table__rule", style: { left: 0, top: headRuleTop, width: plainWidth * CW, height: line } }));
      if (selectable) {
        rules.push(
          h("span", {
            key: "sel",
            className: "tui-table__selection",
            "aria-hidden": true,
            style: { width: plainWidth * CW, transform: "translateY(" + (2 + selected) * CH + "px)" }
          })
        );
      }
    }

    var style = { gridTemplateColumns: template };
    if (props.color) style["--tui-frame"] = colorValue(props.color);
    return h(
      "div",
      {
        className: cx("tui-table", grid ? "tui-table--grid" : "tui-table--plain", props.className),
        role: "table",
        tabIndex: selectable ? 0 : undefined,
        onKeyDown: selectable ? listKeys(data.length, selected, c[1], props.onSelect, props.onActivate) : undefined,
        style: merge(style, props.style)
      },
      rules,
      cells
    );
  }

  function treeLines(node, prefix, isLast, isRoot, enumerator, out) {
    var branch = enumerator === "rounded" ? (isLast ? "╰── " : "├── ") : isLast ? "└── " : "├── ";
    if (isRoot) {
      out.push({ prefix: "", branch: "", label: node.label, root: true, tone: node.tone });
    } else {
      out.push({ prefix: prefix, branch: branch, label: node.label, tone: node.tone });
    }
    var kids = node.children || [];
    var next = isRoot ? "" : prefix + (isLast ? "    " : "│   ");
    kids.forEach(function (k, i) {
      treeLines(typeof k === "string" ? { label: k } : k, next, i === kids.length - 1, false, enumerator, out);
    });
  }

  function Tree(props) {
    var lines = [];
    treeLines(props.root, "", true, true, props.enumerator || "rounded", lines);
    return h(
      "div",
      { className: cx("tui-tree", props.reveal && "tui-tree--reveal", props.className), role: "tree", style: props.style },
      lines.map(function (l, i) {
        return h(
          "div",
          { key: i, className: "tui-tree__line", role: "treeitem", style: { "--tui-stagger": i } },
          h("span", { className: "tui-tree__branch", "aria-hidden": true }, l.prefix + l.branch),
          h("span", { className: cx(l.root ? "tui-tree__root" : null, TONES[l.tone]) }, l.label)
        );
      })
    );
  }

  // The tab bar is one SVG so every stroke has the same weight and the corners join.
  function tabGeometry(el, active) {
    var tabs = el.querySelectorAll(".tui-tab");
    var out = [];
    for (var i = 0; i < tabs.length; i++) out.push({ left: tabs[i].offsetLeft, width: tabs[i].offsetWidth });
    return { tabs: out, width: el.clientWidth, active: active };
  }

  function Tabs(props) {
    var tabs = props.tabs || [];
    var c = useCursor(props.active, props.defaultActive || 0, tabs.length);
    var active = c[0];
    var wrap = useRef(null);
    var geo = useState(null);

    useLayoutEffect(
      function () {
        var el = wrap.current;
        if (!el) return;
        geo[1](tabGeometry(el, active));
        var tab = el.querySelectorAll(".tui-tab")[active];
        if (tab && el.contains(document.activeElement) && document.activeElement !== tab) tab.focus();
      },
      [active, tabs.length, props.cols]
    );

    function pick(i) {
      c[1](i);
      if (props.onChange) props.onChange(i);
    }

    var svg = null;
    var g = geo[0];
    if (g && g.tabs.length) {
      var top = CH / 2;
      var base = 2 * CH + CH / 2;
      var r = 4.5;
      var outlines = g.tabs.map(function (t, i) {
        var x1 = t.left + CW / 2;
        var x2 = t.left + t.width - CW / 2;
        return h("path", {
          key: i,
          className: "tui-tabs__outline",
          d: "M" + x1 + " " + base + " V" + (top + r) + " Q" + x1 + " " + top + " " + (x1 + r) + " " + top + " H" + (x2 - r) + " Q" + x2 + " " + top + " " + x2 + " " + (top + r) + " V" + base
        });
      });
      // Baseline runs between tabs are fixed; each tab's own bottom line opens from its centre when it is active.
      var edges = g.tabs.map(function (t) { return [t.left + CW / 2, t.left + t.width - CW / 2]; });
      var runs = "M0 " + base + " H" + edges[0][0];
      for (var k = 1; k < edges.length; k++) runs += " M" + edges[k - 1][1] + " " + base + " H" + edges[k][0];
      runs += " M" + edges[edges.length - 1][1] + " " + base + " H" + g.width;
      outlines.push(h("path", { key: "runs", className: "tui-tabs__base", d: runs }));
      edges.forEach(function (e, i) {
        var mid = (e[0] + e[1]) / 2;
        var open = i === active && "tui-tabs__floor--open";
        outlines.push(h("path", { key: "fl" + i, className: cx("tui-tabs__floor", "tui-tabs__floor--left", open), d: "M" + e[0] + " " + base + " H" + mid }));
        outlines.push(h("path", { key: "fr" + i, className: cx("tui-tabs__floor", "tui-tabs__floor--right", open), d: "M" + mid + " " + base + " H" + e[1] }));
      });
      svg = h("svg", { className: "tui-tabs__lines", width: g.width, height: 3 * CH, "aria-hidden": true }, outlines);
    }

    return h(
      "div",
      {
        className: cx("tui-tabs", props.className),
        role: "tablist",
        ref: wrap,
        onKeyDown: listKeys(tabs.length, active, c[1], props.onChange, null, true),
        style: merge({ "--tui-cols": props.cols || 60 }, props.style)
      },
      svg,
      tabs.map(function (t, i) {
        return h(
          "button",
          {
            key: i,
            type: "button",
            role: "tab",
            tabIndex: i === active ? 0 : -1,
            "aria-selected": i === active,
            className: cx("tui-tab", i === active && "tui-tab--active"),
            onClick: function () { pick(i); }
          },
          t
        );
      })
    );
  }

  var SPINNERS = {
    line: { frames: ["|", "/", "-", "\\"], fps: 10 },
    dot: { frames: ["⣾ ", "⣽ ", "⣻ ", "⢿ ", "⡿ ", "⣟ ", "⣯ ", "⣷ "], fps: 10 },
    minidot: { frames: ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"], fps: 12 },
    jump: { frames: ["⢄", "⢂", "⢁", "⡁", "⡈", "⡐", "⡠"], fps: 10 },
    pulse: { frames: ["█", "▓", "▒", "░"], fps: 8 },
    points: { frames: ["∙∙∙", "●∙∙", "∙●∙", "∙∙●"], fps: 7 },
    meter: { frames: ["▱▱▱", "▰▱▱", "▰▰▱", "▰▰▰", "▰▰▱", "▰▱▱", "▱▱▱"], fps: 7 },
    ellipsis: { frames: ["", ".", "..", "..."], fps: 3 }
  };

  Object.keys(SPINNERS).forEach(function (k) {
    SPINNERS[k].width = SPINNERS[k].frames.reduce(function (m, f) { return Math.max(m, f.length); }, 1);
  });

  function Spinner(props) {
    var kind = SPINNERS[props.kind] || SPINNERS.dot;
    var state = useState(props.frame || 0);
    var frame = state[0];
    var setFrame = state[1];
    var still = props.still || reducedMotion();
    useEffect(
      function () {
        if (still) return undefined;
        var id = setInterval(function () {
          setFrame(function (f) { return (f + 1) % kind.frames.length; });
        }, 1000 / kind.fps);
        return function () { clearInterval(id); };
      },
      [kind, still]
    );
    return h(
      "span",
      { className: cx(props.className), role: "status", style: props.style },
      h(
        "span",
        {
          className: cx("tui-spinner", props.tone && TONES[props.tone]),
          "aria-hidden": true,
          style: { width: cols(kind.width), overflow: "hidden", verticalAlign: "top", height: CH + "px" }
        },
        kind.frames[frame % kind.frames.length]
      ),
      props.label != null ? h("span", null, props.label) : null
    );
  }

  function Progress(props) {
    var width = props.cols || 40;
    var v = clamp(props.value || 0, 0, 1);
    var cellsFilled = props.stepped ? Math.round(v * width * 2) / 2 : v * width;
    return h(
      "div",
      {
        className: cx("tui-progress", props.indeterminate && "tui-progress--indeterminate", props.className),
        role: "progressbar",
        "aria-valuemin": 0,
        "aria-valuemax": 100,
        "aria-valuenow": props.indeterminate ? undefined : Math.round(v * 100),
        style: merge({ "--tui-cols": width }, props.style)
      },
      h(
        "span",
        { className: "tui-progress__track" },
        h("span", { className: "tui-progress__empty", "aria-hidden": true }, repeat("░", width)),
        h("span", { className: "tui-progress__fill", style: props.indeterminate ? null : { width: cellsFilled * CW + "px" } })
      ),
      props.showPercent === false || props.indeterminate
        ? null
        : h("span", { className: "tui-progress__percent" }, pad(Math.round(v * 100) + "%", 4, "right"))
    );
  }

  function StatusBar(props) {
    var items = props.items || [];
    return h(
      "div",
      { className: cx("tui-statusbar", props.className), style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style) },
      props.mode != null ? h("span", { className: "tui-statusbar__mode", key: String(props.mode) }, props.mode) : null,
      h("span", { className: "tui-statusbar__text" }, props.text),
      items.map(function (it, i) {
        return h("span", { key: i, className: cx("tui-statusbar__item", it.tone && "tui-statusbar__item--" + it.tone) }, it.label);
      })
    );
  }


  // Desktop and Window: ImGui-style subwindows drawn as TUI panels.
  var DesktopContext = React.createContext(null);

  function Desktop(props) {
    var ref = useRef(null);
    var counter = useRef(10);
    var focus = useState(props.defaultFocus || null);
    var size = useState({ width: 0, height: 0 });

    useLayoutEffect(function () {
      var el = ref.current;
      if (!el) return undefined;
      function measure() {
        size[1]({ width: el.clientWidth, height: el.clientHeight });
      }
      measure();
      if (typeof ResizeObserver === "undefined") return undefined;
      var ro = new ResizeObserver(measure);
      ro.observe(el);
      return function () { ro.disconnect(); };
    }, []);

    var ctx = {
      focused: focus[0],
      size: size[0],
      raise: function (id) {
        counter.current += 1;
        focus[1](id);
        return counter.current;
      }
    };

    var style = merge(
      {
        width: props.cols ? cols(props.cols) : "100%",
        height: props.rows ? rows(props.rows) : "100%"
      },
      props.style
    );
    return h(
      DesktopContext.Provider,
      { value: ctx },
      h("div", { ref: ref, className: cx("tui-desktop", props.pattern !== false && "tui-desktop--dots", props.className), style: style }, props.children)
    );
  }

  var windowSeq = 0;

  function Window(props) {
    var desk = React.useContext(DesktopContext);
    var idRef = useRef(props.id || "tui-window-" + ++windowSeq);
    var id = idRef.current;
    var bodyRef = useRef(null);

    var pos = useState({ x: (props.x || 0) * CW, y: (props.y || 0) * CH });
    var dim = useState({ w: (props.cols || 30) * CW, h: (props.rows || 10) * CH });
    var collapsedState = useState(!!props.defaultCollapsed);
    var collapsed = props.collapsed == null ? collapsedState[0] : props.collapsed;
    var drag = useState(null);
    var z = useState(props.z || 10);
    var closing = useState(false);
    var closed = useState(false);
    var thumb = useState(null);

    var minW = (props.minCols || 16) * CW;
    var minH = (props.minRows || 4) * CH;
    var focused = desk ? desk.focused === id : !!props.focused;

    function raise() {
      if (desk) z[1](desk.raise(id));
    }

    function clampPos(x, y, w) {
      if (!desk || !desk.size.width) return { x: Math.max(0, x), y: Math.max(0, y) };
      return {
        x: clamp(x, 0, Math.max(0, desk.size.width - w)),
        y: clamp(y, 0, Math.max(0, desk.size.height - 2 * CH))
      };
    }

    function snap(v, unit) {
      return Math.round(v / unit) * unit;
    }

    function setCollapsed(v) {
      if (props.collapsed == null) collapsedState[1](v);
      if (props.onCollapse) props.onCollapse(v);
    }

    // Controlled position and size follow their props.
    useEffect(function () {
      if (props.x != null || props.y != null) pos[1]({ x: (props.x || 0) * CW, y: (props.y || 0) * CH });
    }, [props.x, props.y]);
    useEffect(function () {
      if (props.cols != null || props.rows != null) dim[1]({ w: (props.cols || 30) * CW, h: (props.rows || 10) * CH });
    }, [props.cols, props.rows]);
    useEffect(function () {
      if (props.focused && desk) z[1](desk.raise(id));
    }, [props.focused]);

    function startDrag(kind, e) {
      if (e.button !== 0) return;
      e.preventDefault();
      raise();
      var start = { px: e.clientX, py: e.clientY, x: pos[0].x, y: pos[0].y, w: dim[0].w, h: dim[0].h };
      drag[1](kind);
      function move(ev) {
        var dx = ev.clientX - start.px;
        var dy = ev.clientY - start.py;
        if (kind === "move") {
          pos[1](clampPos(start.x + dx, start.y + dy, start.w));
          if (props.onDragMove) props.onDragMove(ev);
        } else dim[1]({ w: Math.max(minW, start.w + dx), h: Math.max(minH, start.h + dy) });
      }
      function up(ev) {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        drag[1](null);
        // A host (DockArea) may take the window over instead of letting it settle.
        if (kind === "move" && props.onDragEnd && props.onDragEnd(ev) === true) return;
        // Settle on the cell grid.
        pos[1](function (p) {
          var c = clampPos(snap(p.x, CW), snap(p.y, CH), dim[0].w);
          if (props.onMove) props.onMove(c.x / CW, c.y / CH);
          return c;
        });
        dim[1](function (d) {
          var n = { w: Math.max(minW, snap(d.w, CW)), h: Math.max(minH, snap(d.h, CH)) };
          if (kind === "resize" && props.onResize) props.onResize(n.w / CW, n.h / CH);
          return n;
        });
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }

    function onKey(e) {
      var step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
      if (step) {
        e.preventDefault();
        if (e.shiftKey) {
          dim[1]({ w: Math.max(minW, dim[0].w + step[0] * CW), h: Math.max(minH, dim[0].h + step[1] * CH) });
        } else {
          pos[1](clampPos(pos[0].x + step[0] * CW, pos[0].y + step[1] * CH, dim[0].w));
        }
      } else if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        if (props.collapsible !== false) setCollapsed(!collapsed);
      } else if ((e.key === "Escape" || e.key === "w") && props.closable) {
        e.preventDefault();
        close();
      }
    }

    function close() {
      closing[1](true);
      setTimeout(function () {
        if (props.onClose) props.onClose();
        else closed[1](true);
      }, reducedMotion() ? 0 : 160);
    }

    // The scroll thumb rides on the right frame line.
    function updateThumb() {
      var el = bodyRef.current;
      if (!el) return;
      if (el.scrollHeight <= el.clientHeight + 1) {
        thumb[1](null);
        return;
      }
      var track = el.clientHeight;
      var len = Math.max(CH, (el.clientHeight / el.scrollHeight) * track);
      var top = (el.scrollTop / (el.scrollHeight - el.clientHeight)) * (track - len);
      thumb[1]({ top: top, height: len });
    }

    useLayoutEffect(updateThumb, [dim[0].w, dim[0].h, collapsed, props.children]);

    if (closed[0]) return null;

    var height = collapsed ? 2 * CH : dim[0].h;
    var showChrome = props.collapsible !== false;
    return h(
      "section",
      {
        className: cx(
          "tui-window",
          focused && "tui-window--focused",
          collapsed && "tui-window--collapsed",
          drag[0] && "tui-window--dragging",
          closing[0] && "tui-window--closing",
          props.className
        ),
        "aria-label": typeof props.title === "string" ? props.title : undefined,
        onPointerDown: raise,
        style: merge(
          {
            left: pos[0].x + "px",
            top: pos[0].y + "px",
            width: dim[0].w + "px",
            height: height + "px",
            zIndex: z[0]
          },
          props.style
        )
      },
      h(
        "div",
        {
          className: "tui-window__titlebar",
          tabIndex: 0,
          onPointerDown: props.draggable === false ? undefined : function (e) { startDrag("move", e); },
          onDoubleClick: showChrome ? function () { setCollapsed(!collapsed); } : undefined,
          onKeyDown: onKey,
          onFocus: raise
        },
        h(
          "span",
          { className: "tui-window__title" },
          showChrome
            ? h(
                "button",
                {
                  type: "button",
                  className: "tui-window__toggle",
                  "aria-label": collapsed ? "Expand" : "Collapse",
                  "aria-expanded": !collapsed,
                  onPointerDown: function (e) { e.stopPropagation(); raise(); },
                  onClick: function () { setCollapsed(!collapsed); }
                },
                "▾"
              )
            : null,
          showChrome ? " " : null,
          props.title
        ),
        props.closable
          ? h(
              "button",
              {
                type: "button",
                className: "tui-window__close",
                "aria-label": "Close",
                onPointerDown: function (e) { e.stopPropagation(); },
                onClick: close
              },
              "×"
            )
          : null
      ),
      h(
        "div",
        { className: "tui-window__body", ref: bodyRef, onScroll: updateThumb, "aria-hidden": collapsed },
        props.children
      ),
      thumb[0] && !collapsed
        ? h("span", { className: "tui-window__thumb", "aria-hidden": true, style: { top: CH + thumb[0].top + "px", height: thumb[0].height + "px" } })
        : null,
      props.resizable !== false && !collapsed
        ? h("span", {
            className: "tui-window__grip",
            "aria-hidden": true,
            onPointerDown: function (e) { e.stopPropagation(); startDrag("resize", e); }
          })
        : null
    );
  }


  // Qt-style widgets.

  // Close a popup on a pointer down outside its parts, or on Escape.
  function useDismiss(open, refs, onDismiss) {
    var cb = useRef(onDismiss);
    cb.current = onDismiss;
    useEffect(
      function () {
        if (!open) return undefined;
        function down(e) {
          for (var i = 0; i < refs.length; i++) {
            if (refs[i].current && refs[i].current.contains(e.target)) return;
          }
          cb.current();
        }
        document.addEventListener("pointerdown", down, true);
        return function () { document.removeEventListener("pointerdown", down, true); };
      },
      [open]
    );
  }

  function useControlled(value, initial) {
    var st = useState(initial);
    var controlled = value !== undefined && value !== null;
    return [controlled ? value : st[0], st[1], controlled];
  }

  function Checkbox(props) {
    var c = useControlled(props.checked, props.defaultChecked == null ? false : props.defaultChecked);
    var checked = c[0];
    function toggle() {
      if (props.disabled) return;
      var next = checked === "mixed" ? true : !checked;
      if (!c[2]) c[1](next);
      if (props.onChange) props.onChange(next);
    }
    return h(
      "button",
      {
        type: "button",
        role: "checkbox",
        "aria-checked": checked === "mixed" ? "mixed" : !!checked,
        disabled: props.disabled,
        className: cx("tui-check", checked === true && "tui-check--on", checked === "mixed" && "tui-check--mixed", props.className),
        onClick: toggle,
        style: props.style
      },
      h(
        "span",
        { className: "tui-check__box", "aria-hidden": true },
        "[",
        h("span", { className: "tui-check__mark" }, h("span", { className: "tui-check__tick" }, "✓"), h("span", { className: "tui-check__dash" }, "-")),
        "]"
      ),
      props.label != null ? h("span", { className: "tui-check__label" }, " ", props.label) : null
    );
  }

  function RadioGroup(props) {
    var options = props.options || [];
    var c = useControlled(props.value, props.defaultValue != null ? props.defaultValue : options.length ? options[0].value : null);
    var value = c[0];
    var refs = useRef([]);
    var horizontal = props.orientation === "horizontal";
    function choose(i, focus) {
      var o = options[i];
      if (!o || o.disabled) return;
      if (!c[2]) c[1](o.value);
      if (props.onChange) props.onChange(o.value);
      if (focus && refs.current[i]) refs.current[i].focus();
    }
    var current = Math.max(0, options.findIndex(function (o) { return o.value === value; }));
    function onKey(e) {
      var d = { ArrowDown: 1, ArrowRight: 1, j: 1, l: 1, ArrowUp: -1, ArrowLeft: -1, k: -1, h: -1 }[e.key];
      if (!d) return;
      e.preventDefault();
      var n = current;
      for (var step = 0; step < options.length; step++) {
        n = (n + d + options.length) % options.length;
        if (!options[n].disabled) break;
      }
      choose(n, true);
    }
    return h(
      "div",
      {
        role: "radiogroup",
        "aria-label": props.label,
        className: cx("tui-radios", horizontal && "tui-radios--horizontal", props.className),
        onKeyDown: onKey,
        style: props.style
      },
      options.map(function (o, i) {
        var on = o.value === value;
        return h(
          "button",
          {
            key: optionKey(o, i),
            type: "button",
            role: "radio",
            "aria-checked": on,
            disabled: o.disabled,
            tabIndex: i === current ? 0 : -1,
            ref: function (el) { refs.current[i] = el; },
            className: cx("tui-radio", on && "tui-radio--on"),
            onClick: function () { choose(i, false); }
          },
          h("span", { className: "tui-radio__box", "aria-hidden": true }, "(", h("span", { className: "tui-radio__dot" }, "●"), ")"),
          h("span", { className: "tui-radio__label" }, " ", o.label)
        );
      })
    );
  }

  function Switch(props) {
    var c = useControlled(props.checked, !!props.defaultChecked);
    var on = !!c[0];
    function toggle() {
      if (props.disabled) return;
      if (!c[2]) c[1](!on);
      if (props.onChange) props.onChange(!on);
    }
    return h(
      "button",
      {
        type: "button",
        role: "switch",
        "aria-checked": on,
        disabled: props.disabled,
        className: cx("tui-switch", on && "tui-switch--on", props.className),
        onClick: toggle,
        style: props.style
      },
      h("span", { className: "tui-switch__track", "aria-hidden": true }, h("span", { className: "tui-switch__knob" })),
      props.label != null ? h("span", { className: "tui-switch__label" }, " ", props.label) : null
    );
  }

  // A floating list of rows with a highlight bar that glides; used by ComboBox, Menu and ContextMenu.
  function selectable(it) {
    return it && !it.separator && !it.disabled;
  }

  function stepCursor(items, from, d) {
    var n = from;
    for (var i = 0; i < items.length; i++) {
      n = (n + d + items.length) % items.length;
      if (selectable(items[n])) return n;
    }
    return from;
  }

  function firstSelectable(items) {
    for (var i = 0; i < items.length; i++) if (selectable(items[i])) return i;
    return 0;
  }

  function PopupRows(props) {
    var items = props.items || [];
    var checks = items.some(function (it) { return it.checked != null; });
    var hasSub = items.some(function (it) { return it.submenu; });
    var hasHint = items.some(function (it) { return it.shortcut; });
    return h(
      "div",
      { className: "tui-popup__rows", role: props.role || "menu" },
      h("span", {
        className: "tui-popup__bar",
        "aria-hidden": true,
        style: { transform: "translateY(calc(" + props.cursor + " * var(--tui-row, " + CH + "px)))", opacity: selectable(items[props.cursor]) && props.showBar !== false ? 1 : 0 }
      }),
      items.map(function (it, i) {
        if (it.separator) return h("div", { key: "sep" + i, className: "tui-popup__sep", role: "separator" });
        var at = i === props.cursor;
        return h(
          "div",
          {
            key: it.key || it.value || it.label || i,
            role: props.itemRole || (checks && it.checked != null ? "menuitemcheckbox" : "menuitem"),
            "aria-checked": !props.itemRole && checks && it.checked != null ? !!it.checked : undefined,
            "aria-disabled": it.disabled || undefined,
            "aria-selected": props.itemRole === "option" ? !!it.selected : undefined,
            "aria-haspopup": it.submenu ? "menu" : undefined,
            className: cx("tui-popup__item", at && "tui-popup__item--cursor", it.disabled && "tui-popup__item--disabled", it.selected && "tui-popup__item--selected"),
            onMouseEnter: function () { if (selectable(it) && props.onCursor) props.onCursor(i, "pointer"); },
            onMouseDown: function (e) { e.preventDefault(); },
            onClick: function () { if (selectable(it) && props.onChoose) props.onChoose(i); }
          },
          checks ? h("span", { className: "tui-popup__check", "aria-hidden": true }, it.checked ? "✓ " : "  ") : null,
          h("span", { className: "tui-popup__label" }, it.label),
          hasHint ? h("span", { className: "tui-popup__hint" }, it.shortcut || "") : null,
          hasSub ? h("span", { className: "tui-popup__arrow", "aria-hidden": true }, it.submenu ? " ▸" : "  ") : null
        );
      })
    );
  }

  function ComboBox(props) {
    var options = props.options || [];
    var c = useControlled(props.value, props.defaultValue != null ? props.defaultValue : null);
    var value = c[0];
    var open = useState(!!props.defaultOpen);
    var selectedIndex = options.findIndex(function (o) { return o.value === value; });
    var cur = useState(Math.max(0, selectedIndex));
    var wrap = useRef(null);
    var width = props.cols || 20;
    var sheet = useState(null);
    var draft = useState(null);
    useDismiss(open[0] && !sheet[0], [wrap], function () { open[1](false); });

    function show() {
      cur[1](Math.max(0, selectedIndex));
      sheet[1](mobileRoot(wrap.current));
      draft[1](value);
      open[1](true);
    }
    function comboSheet() {
      var title = props.label || props.placeholder || "Choose";
      function close() { open[1](false); }
      if (props.mobile === "wheel") {
        var live = options.filter(function (o) { return !o.disabled; });
        var pickVal = draft[0] != null ? draft[0] : live.length ? live[0].value : null;
        return h(
          Sheet,
          {
            inline: true,
            open: open[0],
            onClose: close,
            title: title,
            actions: [
              h(Button, {
                key: "done",
                focused: true,
                onClick: function () {
                  var i = options.findIndex(function (o) { return o.value === pickVal; });
                  if (i >= 0) choose(i);
                  else close();
                }
              }, "Done")
            ]
          },
          h(Picker, { options: live, value: pickVal, label: title, onChange: function (v) { draft[1](v); } })
        );
      }
      return h(
        Sheet,
        { inline: true, open: open[0], onClose: close, title: title, className: "tui-combo__sheet" },
        h(
          "div",
          { role: "menu", "aria-label": title },
          options.map(function (o, i) {
            return h(Cell, {
              key: o.value != null ? String(o.value) : i,
              role: "menuitemradio",
              icon: o.icon,
              title: o.label,
              description: o.description,
              selected: i === selectedIndex,
              disabled: o.disabled,
              chevron: false,
              onClick: function () { choose(i); }
            });
          })
        )
      );
    }
    function choose(i) {
      var o = options[i];
      if (!o || o.disabled) return;
      if (!c[2]) c[1](o.value);
      if (props.onChange) props.onChange(o.value);
      open[1](false);
    }
    function onKey(e) {
      if (props.disabled) return;
      var k = e.key;
      if (!open[0]) {
        if (k === "ArrowDown" || k === "ArrowUp" || k === "Enter" || k === " ") {
          e.preventDefault();
          show();
        }
        return;
      }
      if (k === "Escape") {
        e.preventDefault();
        open[1](false);
      } else if (k === "ArrowDown" || k === "ArrowUp") {
        e.preventDefault();
        cur[1](stepCursor(options, cur[0], k === "ArrowDown" ? 1 : -1));
      } else if (k === "Home" || k === "End") {
        e.preventDefault();
        cur[1](k === "Home" ? firstSelectable(options) : stepCursor(options, 0, -1));
      } else if (k === "Enter" || k === " ") {
        e.preventDefault();
        choose(cur[0]);
      } else if (k === "Tab") {
        open[1](false);
      } else if (k.length === 1) {
        var lower = k.toLowerCase();
        for (var s = 1; s <= options.length; s++) {
          var n = (cur[0] + s) % options.length;
          if (selectable(options[n]) && String(options[n].label).toLowerCase().charAt(0) === lower) {
            cur[1](n);
            break;
          }
        }
      }
    }
    var label = selectedIndex >= 0 ? options[selectedIndex].label : null;
    var rows = options.map(function (o, i) { return merge(o, { selected: i === selectedIndex }); });
    return h(
      "div",
      { className: cx("tui-combo", open[0] && "tui-combo--open", props.className), ref: wrap, style: merge({ "--tui-cols": width }, props.style) },
      h(
        "button",
        {
          type: "button",
          className: "tui-combo__button",
          role: "combobox",
          "aria-expanded": open[0],
          "aria-haspopup": "listbox",
          "aria-label": props.label,
          disabled: props.disabled,
          onClick: function () { if (open[0]) open[1](false); else show(); },
          onKeyDown: onKey
        },
        h("span", { className: cx("tui-combo__value", label == null && "tui-combo__placeholder") }, label != null ? label : props.placeholder || "Select…"),
        h("span", { className: "tui-combo__arrow", "aria-hidden": true }, "▾")
      ),
      open[0] && !sheet[0]
        ? h(
            "div",
            { className: "tui-popup tui-combo__popup", style: { width: cols(Math.max(width, 10)) } },
            h(PopupRows, { items: rows, cursor: cur[0], role: "listbox", itemRole: "option", onCursor: function (i) { cur[1](i); }, onChoose: choose })
          )
        : null,
      sheet[0] ? h(MobilePortal, { target: sheet[0] }, comboSheet()) : null
    );
  }

  function SpinBox(props) {
    var min = props.min == null ? -Infinity : props.min;
    var max = props.max == null ? Infinity : props.max;
    var step = props.step || 1;
    var c = useControlled(props.value, props.defaultValue != null ? props.defaultValue : Math.max(0, min === -Infinity ? 0 : min));
    var value = c[0];
    var dir = useState(0);
    var decimals = props.decimals != null ? props.decimals : String(step).indexOf(".") === -1 ? 0 : String(step).split(".")[1].length;
    function set(v, d) {
      var n = clamp(Math.round(v / step) * step, min, max);
      n = Number(n.toFixed(decimals));
      if (n === value) return;
      dir[1](d);
      if (!c[2]) c[1](n);
      if (props.onChange) props.onChange(n);
    }
    function onKey(e) {
      var k = e.key;
      if (k === "ArrowUp" || k === "+" || k === "k") { e.preventDefault(); set(value + step, 1); }
      else if (k === "ArrowDown" || k === "-" || k === "j") { e.preventDefault(); set(value - step, -1); }
      else if (k === "PageUp") { e.preventDefault(); set(value + step * 10, 1); }
      else if (k === "PageDown") { e.preventDefault(); set(value - step * 10, -1); }
      else if (k === "Home" && min !== -Infinity) { e.preventDefault(); set(min, -1); }
      else if (k === "End" && max !== Infinity) { e.preventDefault(); set(max, 1); }
    }
    var width = props.cols || 6;
    var text = (props.prefix || "") + value.toFixed(decimals) + (props.suffix || "");
    return h(
      "div",
      {
        className: cx("tui-spin", props.className),
        role: "spinbutton",
        tabIndex: props.disabled ? -1 : 0,
        "aria-valuenow": value,
        "aria-valuemin": min === -Infinity ? undefined : min,
        "aria-valuemax": max === Infinity ? undefined : max,
        "aria-label": props.label,
        onKeyDown: onKey,
        onWheel: function (e) {
          if (document.activeElement !== e.currentTarget) return;
          e.preventDefault();
          set(value + (e.deltaY < 0 ? step : -step), e.deltaY < 0 ? 1 : -1);
        },
        style: props.style
      },
      h("button", { type: "button", tabIndex: -1, className: "tui-spin__btn", "aria-label": "Decrease", disabled: value <= min, onClick: function () { set(value - step, -1); } }, "−"),
      h(
        "span",
        { className: "tui-spin__value", style: { width: cols(width + 2) } },
        h("span", { key: text, className: cx("tui-spin__digits", dir[0] > 0 && "tui-spin__digits--up", dir[0] < 0 && "tui-spin__digits--down") }, pad(text, width, "right"))
      ),
      h("button", { type: "button", tabIndex: -1, className: "tui-spin__btn", "aria-label": "Increase", disabled: value >= max, onClick: function () { set(value + step, 1); } }, "+")
    );
  }

  function Slider(props) {
    var min = props.min == null ? 0 : props.min;
    var max = props.max == null ? 100 : props.max;
    var step = props.step || 1;
    var width = props.cols || 30;
    var c = useControlled(props.value, props.defaultValue != null ? props.defaultValue : min);
    var value = c[0];
    var drag = useState(null);
    var track = useRef(null);
    function set(v) {
      var n = clamp(Math.round((v - min) / step) * step + min, min, max);
      if (n === value) return;
      if (!c[2]) c[1](n);
      if (props.onChange) props.onChange(n);
    }
    var span = (width - 1) * CW;
    function fromX(clientX) {
      var r = track.current.getBoundingClientRect();
      var f = clamp((clientX - r.left - CW / 2) / span, 0, 1);
      return { f: f, v: min + f * (max - min) };
    }
    function down(e) {
      if (props.disabled || e.button !== 0) return;
      e.preventDefault();
      e.currentTarget.focus();
      var p = fromX(e.clientX);
      drag[1](p.f);
      set(p.v);
      function move(ev) {
        var q = fromX(ev.clientX);
        drag[1](q.f);
        set(q.v);
      }
      function up() {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        drag[1](null);
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }
    function onKey(e) {
      var k = e.key;
      var big = Math.max(step, (max - min) / 10);
      if (k === "ArrowRight" || k === "ArrowUp" || k === "l") { e.preventDefault(); set(value + step); }
      else if (k === "ArrowLeft" || k === "ArrowDown" || k === "h") { e.preventDefault(); set(value - step); }
      else if (k === "PageUp") { e.preventDefault(); set(value + big); }
      else if (k === "PageDown") { e.preventDefault(); set(value - big); }
      else if (k === "Home") { e.preventDefault(); set(min); }
      else if (k === "End") { e.preventDefault(); set(max); }
    }
    var f = drag[0] != null ? drag[0] : (value - min) / (max - min || 1);
    var x = f * span;
    return h(
      "div",
      { className: cx("tui-slider", drag[0] != null && "tui-slider--dragging", props.className), style: props.style },
      h(
        "span",
        {
          className: "tui-slider__track",
          ref: track,
          role: "slider",
          tabIndex: props.disabled ? -1 : 0,
          "aria-valuemin": min,
          "aria-valuemax": max,
          "aria-valuenow": value,
          "aria-label": props.label,
          onPointerDown: down,
          onKeyDown: onKey,
          style: { width: cols(width) }
        },
        h("span", { className: "tui-slider__fill", style: { width: x + CW / 2 + "px" } }),
        h("span", { className: "tui-slider__knob", style: { transform: "translateX(" + x + "px)" } })
      ),
      props.showValue === false ? null : h("span", { className: "tui-slider__value" }, " " + pad(String(value) + (props.suffix || ""), props.valueCols || String(max).length + (props.suffix || "").length, "right"))
    );
  }

  // One menu panel: keyboard and pointer, one level of submenu.
  function MenuPanel(props) {
    var items = props.items || [];
    var cur = useState(props.pointerOpened ? -1 : firstSelectable(items));
    var sub = useState(null);
    var panel = useRef(null);
    var cursor = cur[0];

    useEffect(function () {
      if (props.autoFocus !== false && panel.current) panel.current.focus({ preventScroll: true });
    }, []);

    function activate(i) {
      var it = items[i];
      if (!selectable(it)) return;
      if (it.submenu) {
        sub[1](i);
        return;
      }
      if (it.onSelect) it.onSelect(it);
      if (props.onAction) props.onAction(it);
      if (props.onDone) props.onDone();
    }

    function onKey(e) {
      var k = e.key;
      if (sub[0] != null) return;
      if (k === "ArrowDown" || k === "j") { e.preventDefault(); cur[1](stepCursor(items, cursor < 0 ? items.length - 1 : cursor, 1)); }
      else if (k === "ArrowUp" || k === "k") { e.preventDefault(); cur[1](stepCursor(items, cursor < 0 ? 0 : cursor, -1)); }
      else if (k === "Home") { e.preventDefault(); cur[1](firstSelectable(items)); }
      else if (k === "End") { e.preventDefault(); cur[1](stepCursor(items, 0, -1)); }
      else if (k === "Enter" || k === " ") { e.preventDefault(); if (cursor >= 0) activate(cursor); }
      else if (k === "ArrowRight" || k === "l") {
        e.preventDefault();
        if (cursor >= 0 && items[cursor] && items[cursor].submenu) sub[1](cursor);
        else if (props.onRight) props.onRight();
      } else if (k === "ArrowLeft" || k === "h") {
        e.preventDefault();
        if (props.depth) { if (props.onClose) props.onClose(); }
        else if (props.onLeft) props.onLeft();
      } else if (k === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        if (props.onClose) props.onClose();
      }
    }

    var maxLabel = 0;
    var maxHint = 0;
    var checks = false;
    var subs = false;
    items.forEach(function (it) {
      maxLabel = Math.max(maxLabel, String(it.label || "").length);
      if (it.shortcut) maxHint = Math.max(maxHint, it.shortcut.length);
      if (it.checked != null) checks = true;
      if (it.submenu) subs = true;
    });
    // Frame and item padding take four columns; the hint column has a two-column gap.
    var width = props.cols || Math.max(16, 4 + maxLabel + (checks ? 2 : 0) + (maxHint ? maxHint + 2 : 0) + (subs ? 2 : 0));

    return h(
      "div",
      {
        className: cx("tui-popup", "tui-menu", props.className),
        ref: panel,
        tabIndex: -1,
        onKeyDown: onKey,
        style: merge({ width: cols(width) }, props.style)
      },
      h(PopupRows, {
        items: items,
        cursor: cursor,
        onCursor: function (i) {
          cur[1](i);
          sub[1](items[i] && items[i].submenu ? i : null);
        },
        onChoose: activate
      }),
      sub[0] != null
        ? h(MenuPanel, {
            key: "sub" + sub[0],
            items: items[sub[0]].submenu,
            depth: (props.depth || 0) + 1,
            onAction: props.onAction,
            onDone: props.onDone,
            onClose: function () {
              sub[1](null);
              if (panel.current) panel.current.focus({ preventScroll: true });
            },
            style: { position: "absolute", left: cols(width - 1), top: rows(sub[0]) }
          })
        : null
    );
  }

  function mnemonic(label) {
    var s = String(label);
    var i = s.indexOf("&");
    if (i === -1 || i === s.length - 1) return { text: s, key: null, node: s };
    var text = s.slice(0, i) + s.slice(i + 1);
    return {
      text: text,
      key: s.charAt(i + 1).toLowerCase(),
      node: [s.slice(0, i), h("span", { key: "m", className: "tui-mnemonic" }, s.charAt(i + 1)), s.slice(i + 2)]
    };
  }

  function MenuBar(props) {
    var menus = props.menus || [];
    var open = useState(props.defaultOpen == null ? null : props.defaultOpen);
    var bar = useRef(null);
    var buttons = useRef([]);
    useDismiss(open[0] != null, [bar], function () { open[1](null); });

    useEffect(function () {
      function onKey(e) {
        if (e.key === "F10") {
          e.preventDefault();
          open[1](0);
          return;
        }
        if (e.altKey && !e.ctrlKey && !e.metaKey) {
          for (var i = 0; i < menus.length; i++) {
            var m = mnemonic(menus[i].label);
            if (m.key && e.key.toLowerCase() === m.key) {
              e.preventDefault();
              open[1](i);
              return;
            }
          }
        }
      }
      document.addEventListener("keydown", onKey);
      return function () { document.removeEventListener("keydown", onKey); };
    }, [menus.length]);

    function close(refocus) {
      var was = open[0];
      open[1](null);
      if (refocus && was != null && buttons.current[was]) buttons.current[was].focus();
    }

    return h(
      "div",
      { className: cx("tui-menubar", props.className), role: "menubar", ref: bar, style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style) },
      menus.map(function (m, i) {
        var mn = mnemonic(m.label);
        var isOpen = open[0] === i;
        return h(
          "div",
          { key: i, className: "tui-menubar__slot" },
          h(
            "button",
            {
              type: "button",
              role: "menuitem",
              "aria-haspopup": "menu",
              "aria-expanded": isOpen,
              ref: function (el) { buttons.current[i] = el; },
              className: cx("tui-menubar__item", isOpen && "tui-menubar__item--open"),
              onClick: function () { open[1](isOpen ? null : i); },
              onMouseEnter: function () { if (open[0] != null && open[0] !== i) open[1](i); },
              onKeyDown: function (e) {
                if (e.key === "ArrowDown" || e.key === "Enter" || e.key === " ") { e.preventDefault(); open[1](i); }
                else if (e.key === "ArrowRight") { e.preventDefault(); var n = (i + 1) % menus.length; if (buttons.current[n]) buttons.current[n].focus(); }
                else if (e.key === "ArrowLeft") { e.preventDefault(); var p = (i - 1 + menus.length) % menus.length; if (buttons.current[p]) buttons.current[p].focus(); }
              }
            },
            mn.node
          ),
          isOpen
            ? h(MenuPanel, {
                key: "menu" + i,
                items: m.items,
                className: "tui-menubar__menu",
                onAction: props.onAction,
                onDone: function () { close(true); },
                onClose: function () { close(true); },
                onRight: function () { open[1]((i + 1) % menus.length); },
                onLeft: function () { open[1]((i - 1 + menus.length) % menus.length); }
              })
            : null
        );
      }),
      props.right != null ? h("span", { className: "tui-menubar__right" }, props.right) : null
    );
  }

  function Menu(props) {
    return h(MenuPanel, { items: props.items, onAction: props.onAction, onDone: props.onClose, onClose: props.onClose, cols: props.cols, autoFocus: props.autoFocus, className: props.className, style: props.style });
  }

  function ContextMenu(props) {
    var at = useState(props.defaultPosition ? { x: props.defaultPosition[0] * CW, y: props.defaultPosition[1] * CH } : null);
    var wrap = useRef(null);
    var panelWrap = useRef(null);
    useDismiss(at[0] != null, [panelWrap], function () { at[1](null); });
    return h(
      "div",
      {
        className: cx("tui-context", props.className),
        ref: wrap,
        style: props.style,
        onContextMenu: function (e) {
          e.preventDefault();
          var r = wrap.current.getBoundingClientRect();
          at[1]({ x: Math.round((e.clientX - r.left) / CW) * CW, y: Math.round((e.clientY - r.top) / CH) * CH });
        }
      },
      props.children,
      at[0]
        ? h(
            "div",
            { ref: panelWrap, className: "tui-context__layer", style: { left: at[0].x + "px", top: at[0].y + "px" } },
            h(MenuPanel, { items: props.items, onAction: props.onAction, onDone: function () { at[1](null); }, onClose: function () { at[1](null); }, pointerOpened: true })
          )
        : null
    );
  }

  function Toolbar(props) {
    var items = props.items || [];
    var refs = useRef([]);
    function onKey(e) {
      var d = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (!d) return;
      e.preventDefault();
      var idx = refs.current.indexOf(document.activeElement);
      for (var s = 1; s <= items.length; s++) {
        var n = (idx + d * s + items.length * 2) % items.length;
        if (refs.current[n] && !items[n].disabled) {
          refs.current[n].focus();
          return;
        }
      }
    }
    return h(
      "div",
      { className: cx("tui-toolbar", props.className), role: "toolbar", "aria-label": props.label, onKeyDown: onKey, style: props.style },
      items.map(function (it, i) {
        if (it.separator) {
          refs.current[i] = null;
          return h("span", { key: "s" + i, className: "tui-toolbar__sep", role: "separator", "aria-hidden": true });
        }
        return h(
          "button",
          {
            key: it.key || it.label || i,
            type: "button",
            ref: function (el) { refs.current[i] = el; },
            tabIndex: i === items.findIndex(function (x) { return !x.separator && !x.disabled; }) ? 0 : -1,
            disabled: it.disabled,
            title: props.showLabels === false ? it.label : it.tooltip,
            "aria-pressed": it.checked == null ? undefined : !!it.checked,
            "aria-label": props.showLabels === false ? it.label : undefined,
            className: cx("tui-tool", it.checked && "tui-tool--checked", it.tone && "tui-tool--" + it.tone),
            onClick: it.onClick
          },
          it.icon != null ? h("span", { className: "tui-tool__icon" }, it.icon) : null,
          props.showLabels === false || it.label == null ? null : h("span", { className: "tui-tool__label" }, (it.icon != null ? " " : "") + it.label)
        );
      })
    );
  }

  function Splitter(props) {
    var vertical = props.orientation === "vertical";
    var unit = vertical ? CH : CW;
    var c = useControlled(props.size, props.defaultSize != null ? props.defaultSize : 20);
    var size = c[0];
    var drag = useState(null);
    var wrap = useRef(null);
    var min = props.min || 4;
    function total() {
      var el = wrap.current;
      if (!el) return Infinity;
      return Math.floor((vertical ? el.clientHeight : el.clientWidth) / unit);
    }
    function set(n) {
      n = clamp(n, min, Math.max(min, total() - 1 - (props.minAfter || min)));
      if (!c[2]) c[1](n);
      if (props.onChange) props.onChange(n);
    }
    function down(e) {
      if (e.button !== 0) return;
      e.preventDefault();
      e.currentTarget.focus();
      var r = wrap.current.getBoundingClientRect();
      function at(ev) { return vertical ? ev.clientY - r.top : ev.clientX - r.left; }
      drag[1](size * unit);
      function move(ev) {
        var px = clamp(at(ev) - unit / 2, min * unit, (total() - 1 - (props.minAfter || min)) * unit);
        drag[1](px);
      }
      function up(ev) {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        drag[1](null);
        set(Math.round((at(ev) - unit / 2) / unit));
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }
    function onKey(e) {
      var d = vertical ? { ArrowUp: -1, ArrowDown: 1 }[e.key] : { ArrowLeft: -1, ArrowRight: 1 }[e.key];
      if (d) {
        e.preventDefault();
        set(size + d * (e.shiftKey ? 5 : 1));
      }
    }
    var px = drag[0] != null ? drag[0] : size * unit;
    var kids = React.Children.toArray(props.children);
    var dim = vertical ? "height" : "width";
    var firstStyle = {};
    firstStyle[dim] = px + "px";
    return h(
      "div",
      {
        className: cx("tui-split", vertical ? "tui-split--vertical" : "tui-split--horizontal", drag[0] != null && "tui-split--dragging", props.className),
        ref: wrap,
        style: merge({ width: props.cols ? cols(props.cols) : "100%", height: props.rows ? rows(props.rows) : "100%" }, props.style)
      },
      h("div", { className: "tui-split__pane tui-split__pane--first", style: firstStyle }, kids[0]),
      h("div", {
        className: "tui-split__handle",
        role: "separator",
        tabIndex: 0,
        "aria-orientation": vertical ? "horizontal" : "vertical",
        "aria-valuenow": size,
        onPointerDown: down,
        onKeyDown: onKey
      }),
      h("div", { className: "tui-split__pane tui-split__pane--second" }, kids[1])
    );
  }

  function ScrollArea(props) {
    var view = useRef(null);
    var thumb = useState(null);
    var drag = useState(false);
    function update() {
      var el = view.current;
      if (!el) return;
      if (el.scrollHeight <= el.clientHeight + 1) {
        thumb[1](function (t) { return t === null ? t : null; });
        return;
      }
      var track = el.clientHeight;
      var len = Math.max(CH, (el.clientHeight / el.scrollHeight) * track);
      var top = (el.scrollTop / (el.scrollHeight - el.clientHeight)) * (track - len);
      thumb[1](function (t) {
        if (t && Math.abs(t.top - top) < 0.5 && Math.abs(t.height - len) < 0.5 && t.track === track) return t;
        return { top: top, height: len, track: track };
      });
    }
    useLayoutEffect(update);
    function down(e) {
      if (e.button !== 0 || !thumb[0]) return;
      e.preventDefault();
      var el = view.current;
      var startY = e.clientY;
      var startTop = el.scrollTop;
      var ratio = (el.scrollHeight - el.clientHeight) / (thumb[0].track - thumb[0].height);
      drag[1](true);
      function move(ev) {
        el.scrollTop = startTop + (ev.clientY - startY) * ratio;
      }
      function up() {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        drag[1](false);
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }
    function trackDown(e) {
      if (e.target !== e.currentTarget || !thumb[0]) return;
      var el = view.current;
      var r = e.currentTarget.getBoundingClientRect();
      var y = e.clientY - r.top;
      el.scrollBy({ top: y < thumb[0].top ? -el.clientHeight : el.clientHeight, behavior: reducedMotion() ? "auto" : "smooth" });
    }
    return h(
      "div",
      {
        className: cx("tui-scroll", drag[0] && "tui-scroll--dragging", props.className),
        style: merge({ width: props.cols ? cols(props.cols) : undefined, height: props.rows ? rows(props.rows) : undefined }, props.style)
      },
      h("div", { className: "tui-scroll__view", ref: view, onScroll: update, tabIndex: 0, role: "region", "aria-label": props.label }, props.children),
      thumb[0]
        ? h(
            "span",
            { className: "tui-scroll__track", onPointerDown: trackDown },
            h("span", { className: "tui-scroll__thumb", onPointerDown: down, style: { top: thumb[0].top + "px", height: thumb[0].height + "px" } })
          )
        : null
    );
  }

  var tipSeq = 0;

  function Tooltip(props) {
    var show = useState(false);
    var id = useRef("tui-tip-" + ++tipSeq);
    var timer = useRef(null);
    function enter() {
      clearTimeout(timer.current);
      timer.current = setTimeout(function () { show[1](true); }, props.delay == null ? 450 : props.delay);
    }
    function leave() {
      clearTimeout(timer.current);
      show[1](false);
    }
    useEffect(function () { return function () { clearTimeout(timer.current); }; }, []);
    var child = React.Children.only(props.children);
    var trigger = React.cloneElement(child, { "aria-describedby": show[0] ? id.current : undefined });
    return h(
      "span",
      {
        className: cx("tui-tipwrap", props.className),
        onPointerEnter: enter,
        onPointerLeave: leave,
        onFocus: enter,
        onBlur: leave,
        onKeyDown: function (e) { if (e.key === "Escape") leave(); }
      },
      trigger,
      show[0] || props.open
        ? h("span", { id: id.current, role: "tooltip", className: cx("tui-tip", props.placement === "top" && "tui-tip--top") }, props.text)
        : null
    );
  }

  function flattenTree(node, path, depth, prefix, isLast, expanded, out, rounded) {
    var kids = node.children || [];
    var id = node.id || path;
    out.push({ node: node, id: id, depth: depth, prefix: prefix, isLast: isLast, hasKids: kids.length > 0, open: !!expanded[id] });
    if (kids.length && expanded[id]) {
      var next = depth === 0 ? "" : prefix + (isLast ? "    " : "│   ");
      kids.forEach(function (k, i) {
        var child = typeof k === "string" ? { label: k } : k;
        flattenTree(child, path + "/" + i, depth + 1, next, i === kids.length - 1, expanded, out, rounded);
      });
    }
  }

  function initialExpanded(node, path, depth, out, level) {
    var id = node.id || path;
    if (node.expanded || (level != null && depth < level)) out[id] = true;
    (node.children || []).forEach(function (k, i) {
      if (typeof k !== "string") initialExpanded(k, path + "/" + i, depth + 1, out, level);
    });
    return out;
  }

  function TreeView(props) {
    var exp = useState(function () { return initialExpanded(props.root, "0", 0, {}, props.expandDepth == null ? 1 : props.expandDepth); });
    var rowsList = [];
    flattenTree(props.root, "0", 0, "", true, exp[0], rowsList, props.enumerator !== "default");
    var c = useControlled(props.selected, rowsList.length ? rowsList[0].id : null);
    var selIndex = Math.max(0, rowsList.findIndex(function (r) { return r.id === c[0]; }));
    function select(i) {
      var r = rowsList[i];
      if (!r) return;
      if (!c[2]) c[1](r.id);
      if (props.onSelect) props.onSelect(r.id, r.node);
    }
    function toggle(id, v) {
      var next = merge(exp[0], {});
      next[id] = v == null ? !exp[0][id] : v;
      exp[1](next);
      if (props.onToggle) props.onToggle(id, next[id]);
    }
    function onKey(e) {
      var r = rowsList[selIndex];
      var k = e.key;
      if (k === "ArrowDown" || k === "j") { e.preventDefault(); select(Math.min(rowsList.length - 1, selIndex + 1)); }
      else if (k === "ArrowUp" || k === "k") { e.preventDefault(); select(Math.max(0, selIndex - 1)); }
      else if (k === "Home") { e.preventDefault(); select(0); }
      else if (k === "End") { e.preventDefault(); select(rowsList.length - 1); }
      else if (k === "ArrowRight" || k === "l") {
        e.preventDefault();
        if (r.hasKids && !r.open) toggle(r.id, true);
        else if (r.hasKids) select(selIndex + 1);
      } else if (k === "ArrowLeft" || k === "h") {
        e.preventDefault();
        if (r.hasKids && r.open) toggle(r.id, false);
        else {
          for (var p = selIndex - 1; p >= 0; p--) {
            if (rowsList[p].depth < r.depth) { select(p); break; }
          }
        }
      } else if (k === "Enter" || k === " ") {
        e.preventDefault();
        if (r.hasKids) toggle(r.id);
        if (props.onActivate) props.onActivate(r.id, r.node);
      }
    }
    var rounded = props.enumerator !== "default";
    return h(
      "div",
      { className: cx("tui-treeview", props.className), role: "tree", tabIndex: 0, onKeyDown: onKey, style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style) },
      h("span", { className: "tui-treeview__bar", "aria-hidden": true, style: { transform: "translateY(" + selIndex * CH + "px)" } }),
      rowsList.map(function (r, i) {
        var branch = r.depth === 0 ? "" : r.isLast ? (rounded ? "╰── " : "└── ") : "├── ";
        return h(
          "div",
          {
            key: r.id,
            role: "treeitem",
            "aria-expanded": r.hasKids ? r.open : undefined,
            "aria-selected": i === selIndex,
            "aria-level": r.depth + 1,
            className: cx("tui-treeview__row", i === selIndex && "tui-treeview__row--selected"),
            onClick: function () { select(i); },
            onDoubleClick: function () { if (r.hasKids) toggle(r.id); }
          },
          h("span", { className: "tui-tree__branch", "aria-hidden": true }, r.prefix + branch),
          r.hasKids
            ? h(
                "span",
                {
                  className: cx("tui-treeview__toggle", r.open && "tui-treeview__toggle--open"),
                  "aria-hidden": true,
                  onClick: function (e) { e.stopPropagation(); select(i); toggle(r.id); }
                },
                "▸"
              )
            : null,
          r.hasKids ? " " : null,
          h("span", { className: cx("tui-treeview__label", r.depth === 0 && "tui-tree__root", TONES[r.node.tone]) }, r.node.label)
        );
      })
    );
  }

  var MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
  var DAYS = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

  function parseDate(v) {
    if (!v) return null;
    if (v instanceof Date) return new Date(v.getFullYear(), v.getMonth(), v.getDate());
    var m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(String(v));
    return m ? new Date(+m[1], +m[2] - 1, +m[3]) : null;
  }

  function isoDate(d) {
    function two(n) { return (n < 10 ? "0" : "") + n; }
    return d.getFullYear() + "-" + two(d.getMonth() + 1) + "-" + two(d.getDate());
  }

  function sameDay(a, b) {
    return a && b && a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
  }

  function Calendar(props) {
    var today = parseDate(props.today) || parseDate(new Date());
    var c = useControlled(props.value, props.defaultValue || null);
    var value = parseDate(c[0]);
    var cursorSt = useState(value || today);
    var cursor = cursorSt[0];
    var view = useState({ y: cursor.getFullYear(), m: cursor.getMonth(), dir: 0 });
    var grid = useRef(null);
    var weekStart = props.weekStart == null ? 1 : props.weekStart;

    useEffect(function () {
      if (props.autoFocus && grid.current) grid.current.focus({ preventScroll: true });
    }, []);

    function goto(d, emit) {
      cursorSt[1](d);
      if (d.getFullYear() !== view[0].y || d.getMonth() !== view[0].m) {
        var dir = d > new Date(view[0].y, view[0].m, 1) ? 1 : -1;
        view[1]({ y: d.getFullYear(), m: d.getMonth(), dir: dir });
      }
      if (emit) {
        if (!c[2]) c[1](isoDate(d));
        if (props.onChange) props.onChange(isoDate(d));
      }
    }
    function shiftMonth(n) {
      var d = new Date(view[0].y, view[0].m + n, 1);
      var day = Math.min(cursor.getDate(), new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate());
      goto(new Date(d.getFullYear(), d.getMonth(), day), false);
    }
    function onKey(e) {
      var k = e.key;
      var add = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7, h: -1, l: 1, k: -7, j: 7 }[k];
      if (add) {
        e.preventDefault();
        goto(new Date(cursor.getFullYear(), cursor.getMonth(), cursor.getDate() + add), props.selectOnMove !== false);
      } else if (k === "PageUp" || k === "PageDown") {
        e.preventDefault();
        shiftMonth(k === "PageUp" ? -1 : 1);
      } else if (k === "Enter" || k === " ") {
        e.preventDefault();
        goto(cursor, true);
        if (props.onActivate) props.onActivate(isoDate(cursor));
      } else if (k === "Home") {
        e.preventDefault();
        goto(today, true);
      }
    }

    var first = new Date(view[0].y, view[0].m, 1);
    var offset = (first.getDay() - weekStart + 7) % 7;
    var days = new Date(view[0].y, view[0].m + 1, 0).getDate();
    var cells = [];
    for (var d = 1; d <= days; d++) {
      var date = new Date(view[0].y, view[0].m, d);
      var idx = offset + d - 1;
      cells.push({ d: d, date: date, col: idx % 7, row: Math.floor(idx / 7) });
    }
    var curCell = cells.find(function (x) { return sameDay(x.date, cursor); });
    var title = MONTHS[view[0].m] + " " + view[0].y;
    var weekdays = [];
    for (var w = 0; w < 7; w++) weekdays.push(DAYS[(w + weekStart) % 7]);
    return h(
      "div",
      { className: cx("tui-cal", props.className), style: props.style },
      h(
        "div",
        { className: "tui-cal__head" },
        h("button", { type: "button", className: "tui-cal__nav", tabIndex: -1, "aria-label": "Previous month", onClick: function () { shiftMonth(-1); } }, "◂"),
        h("span", { className: "tui-cal__title", key: title }, pad(title, 18, "center")),
        h("button", { type: "button", className: "tui-cal__nav", tabIndex: -1, "aria-label": "Next month", onClick: function () { shiftMonth(1); } }, "▸")
      ),
      h("div", { className: "tui-cal__weekdays" }, weekdays.map(function (w, i) { return h("span", { key: i, className: "tui-cal__wd" }, w); })),
      h(
        "div",
        {
          className: "tui-cal__grid",
          ref: grid,
          role: "grid",
          tabIndex: 0,
          "aria-label": title,
          onKeyDown: onKey
        },
        curCell
          ? h("span", { className: "tui-cal__cursor", "aria-hidden": true, style: { transform: "translate(calc(" + curCell.col + " * var(--tui-cal-col, " + 3 * CW + "px) + var(--tui-cal-cx, " + -CW / 2 + "px)), calc(" + curCell.row + " * var(--tui-cal-row, " + CH + "px) + var(--tui-cal-cy, 0px)))" } })
          : null,
        h(
          "div",
          { key: view[0].y + "-" + view[0].m, className: cx("tui-cal__days", view[0].dir > 0 && "tui-cal__days--next", view[0].dir < 0 && "tui-cal__days--prev") },
          cells.map(function (x) {
            var sel = sameDay(x.date, value);
            var isCur = sameDay(x.date, cursor);
            return h(
              "span",
              {
                key: x.d,
                role: "gridcell",
                "aria-selected": sel,
                className: cx("tui-cal__day", isCur && "tui-cal__day--cursor", sel && "tui-cal__day--selected", sameDay(x.date, today) && "tui-cal__day--today"),
                style: { left: "calc(" + x.col + " * var(--tui-cal-col, " + 3 * CW + "px))", top: "calc(" + x.row + " * var(--tui-cal-row, " + CH + "px))" },
                onClick: function () {
                  goto(x.date, true);
                  if (props.onActivate) props.onActivate(isoDate(x.date));
                }
              },
              pad(String(x.d), 2, "right")
            );
          })
        )
      )
    );
  }

  function DateEdit(props) {
    var c = useControlled(props.value, props.defaultValue || null);
    var open = useState(!!props.defaultOpen);
    var wrap = useRef(null);
    var btn = useRef(null);
    var sheet = useState(null);
    var draft = useState(null);
    useDismiss(open[0] && !sheet[0], [wrap], function () { open[1](false); });
    function set(v) {
      if (!c[2]) c[1](v);
      if (props.onChange) props.onChange(v);
    }
    function openDate() {
      sheet[1](mobileRoot(wrap.current));
      draft[1](null);
      open[1](true);
    }
    function dateSheet() {
      function day0(v) {
        if (v instanceof Date) return new Date(v.getFullYear(), v.getMonth(), v.getDate());
        var m = /^([0-9]{4})-([0-9]{2})-([0-9]{2})$/.exec(v || "");
        return m ? new Date(+m[1], +m[2] - 1, +m[3]) : null;
      }
      function two(n) { return n < 10 ? "0" + n : String(n); }
      var today = day0(props.today) || day0(new Date());
      var d = draft[0] || day0(c[0]) || today;
      var y = d.getFullYear(), m = d.getMonth(), dd = d.getDate();
      var range = props.yearRange || [today.getFullYear() - 100, today.getFullYear() + 20];
      var years = [];
      for (var k = range[0]; k <= range[1]; k++) years.push({ label: String(k), value: k });
      var days = [];
      for (var j = 1; j <= new Date(y, m + 1, 0).getDate(); j++) days.push({ label: two(j), value: j });
      var months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].map(function (n, i) { return { label: n, value: i }; });
      function update(part, v) {
        draft[1](function (p) {
          var b = p || d;
          var yy = part === "y" ? v : b.getFullYear(), mm = part === "m" ? v : b.getMonth(), x = part === "d" ? v : b.getDate();
          return new Date(yy, mm, Math.min(x, new Date(yy, mm + 1, 0).getDate()));
        });
      }
      function close() { open[1](false); }
      return h(
        Sheet,
        {
          inline: true,
          open: open[0],
          onClose: close,
          title: props.label || "Date",
          actions: [
            h(Button, { key: "done", focused: true, onClick: function () { set(d.getFullYear() + "-" + two(d.getMonth() + 1) + "-" + two(d.getDate())); close(); } }, "Done")
          ]
        },
        h(Picker, {
          label: props.label || "Date",
          columns: [
            { key: "d", label: "Day", options: days, value: dd, onChange: function (v) { update("d", v); } },
            { key: "m", label: "Month", options: months, value: m, onChange: function (v) { update("m", v); } },
            { key: "y", label: "Year", options: years, value: y, onChange: function (v) { update("y", v); } }
          ]
        })
      );
    }
    return h(
      "div",
      { className: cx("tui-combo", "tui-dateedit", open[0] && "tui-combo--open", props.className), ref: wrap, style: merge({ "--tui-cols": 14 }, props.style) },
      h(
        "button",
        {
          type: "button",
          ref: btn,
          className: "tui-combo__button",
          "aria-haspopup": "dialog",
          "aria-expanded": open[0],
          "aria-label": props.label,
          onClick: function () { if (open[0]) open[1](false); else openDate(); },
          onKeyDown: function (e) {
            if ((e.key === "ArrowDown" || e.key === "Enter" || e.key === " ") && !open[0]) {
              e.preventDefault();
              openDate();
            }
          }
        },
        h("span", { className: cx("tui-combo__value", !c[0] && "tui-combo__placeholder") }, c[0] || props.placeholder || "YYYY-MM-DD"),
        h("span", { className: "tui-combo__arrow", "aria-hidden": true }, "▾")
      ),
      open[0] && !sheet[0]
        ? h(
            "div",
            {
              className: "tui-popup tui-combo__popup tui-dateedit__popup",
              onKeyDown: function (e) {
                if (e.key === "Escape") {
                  e.preventDefault();
                  open[1](false);
                  if (btn.current) btn.current.focus();
                }
              }
            },
            h(Calendar, {
              value: c[0],
              today: props.today,
              weekStart: props.weekStart,
              autoFocus: true,
              selectOnMove: false,
              onChange: set,
              onActivate: function (v) {
                set(v);
                open[1](false);
                if (btn.current) btn.current.focus();
              }
            })
          )
        : null,
      sheet[0] ? h(MobilePortal, { target: sheet[0] }, dateSheet()) : null
    );
  }

  function Rule(props) {
    var vertical = props.orientation === "vertical";
    var style = merge({ "--tui-rule": colorValue(props.color) || "var(--border)" }, props.style);
    if (vertical) style.height = props.rows ? rows(props.rows) : "100%";
    else if (props.cols) style.width = cols(props.cols);
    return h(
      "div",
      {
        role: "separator",
        "aria-orientation": vertical ? "vertical" : "horizontal",
        className: cx("tui-rule", vertical ? "tui-rule--vertical" : "tui-rule--horizontal", "tui-rule--" + (props.variant || "light"), props.className),
        style: style
      },
      props.title != null && !vertical ? h("span", { className: cx("tui-rule__title", props.align === "center" && "tui-rule__title--center") }, props.title) : null
    );
  }

  function TabView(props) {
    var tabs = props.tabs || [];
    var c = useControlled(props.active, props.defaultActive || 0);
    var active = c[0];
    function change(i) {
      if (!c[2]) c[1](i);
      if (props.onChange) props.onChange(i);
    }
    var cur = tabs[active] || {};
    return h(
      "div",
      { className: cx("tui-tabview", props.className), style: props.style },
      h(Tabs, { tabs: tabs.map(function (t) { return t.label; }), active: active, onChange: change, cols: props.cols }),
      h("div", { key: active, className: "tui-tabview__panel", role: "tabpanel", style: props.rows ? { minHeight: rows(props.rows) } : null }, cur.content)
    );
  }


  // Colour: hex and HSV helpers.
  function hexToRgb(hex) {
    var m = /^#?([0-9a-f]{6})$/i.exec(String(hex || "").trim());
    if (!m) return null;
    var n = parseInt(m[1], 16);
    return { r: (n >> 16) & 255, g: (n >> 8) & 255, b: n & 255 };
  }

  function rgbToHex(c) {
    function two(v) {
      var s = Math.round(clamp(v, 0, 255)).toString(16);
      return s.length === 1 ? "0" + s : s;
    }
    return "#" + two(c.r) + two(c.g) + two(c.b);
  }

  function rgbToHsv(c) {
    var r = c.r / 255;
    var g = c.g / 255;
    var b = c.b / 255;
    var max = Math.max(r, g, b);
    var min = Math.min(r, g, b);
    var d = max - min;
    var hh = 0;
    if (d) {
      if (max === r) hh = ((g - b) / d) % 6;
      else if (max === g) hh = (b - r) / d + 2;
      else hh = (r - g) / d + 4;
      hh *= 60;
      if (hh < 0) hh += 360;
    }
    return { h: hh, s: max ? d / max : 0, v: max };
  }

  function hsvToRgb(c) {
    var k = function (n) { return (n + c.h / 60) % 6; };
    var f = function (n) { return c.v - c.v * c.s * Math.max(0, Math.min(k(n), 4 - k(n), 1)); };
    return { r: f(5) * 255, g: f(3) * 255, b: f(1) * 255 };
  }

  function cssColorToHex(str) {
    var m = /rgba?\(\s*(\d+)[,\s]+(\d+)[,\s]+(\d+)/.exec(str || "");
    if (m) return rgbToHex({ r: +m[1], g: +m[2], b: +m[3] });
    var hx = hexToRgb(str);
    return hx ? rgbToHex(hx) : null;
  }

  var DEFAULT_SWATCHES = [
    "ansi-black", "ansi-red", "ansi-green", "ansi-yellow", "ansi-blue", "ansi-magenta", "ansi-cyan", "ansi-white",
    "ansi-bright-black", "ansi-bright-red", "ansi-bright-green", "ansi-bright-yellow", "ansi-bright-blue", "ansi-bright-magenta", "ansi-bright-cyan", "ansi-bright-white"
  ];

  function ColorPicker(props) {
    var c = useControlled(props.value, props.defaultValue || "#7571f9");
    var hex = (hexToRgb(c[0]) ? rgbToHex(hexToRgb(c[0])) : "#000000");
    var hsvState = useState(function () { return rgbToHsv(hexToRgb(hex)); });
    var hsv = hsvState[0];
    var draft = useState(null);
    var field = useRef(null);
    var strip = useRef(null);
    var fieldCols = props.cols || 24;
    var fieldRows = props.rows || 8;
    var fw = fieldCols * CW;
    var fh = fieldRows * CH;

    // Follow outside changes without losing the hue of greys.
    useEffect(function () {
      var cur = rgbToHex(hsvToRgb(hsv));
      if (cur !== hex) {
        var next = rgbToHsv(hexToRgb(hex));
        if (next.s === 0 || next.v === 0) next.h = hsv.h;
        hsvState[1](next);
      }
    }, [hex]);

    function commit(nextHsv) {
      hsvState[1](nextHsv);
      var out = rgbToHex(hsvToRgb(nextHsv));
      if (!c[2]) c[1](out);
      if (props.onChange) props.onChange(out);
    }
    function setHex(v) {
      var rgb = hexToRgb(v);
      if (!rgb) return;
      var next = rgbToHsv(rgb);
      if (next.s === 0 || next.v === 0) next.h = hsv.h;
      commit(next);
    }

    function dragOn(el, fn) {
      return function (e) {
        if (e.button !== 0) return;
        e.preventDefault();
        el.current.focus();
        var r = el.current.getBoundingClientRect();
        fn(e, r);
        function move(ev) { fn(ev, r); }
        function up() {
          window.removeEventListener("pointermove", move);
          window.removeEventListener("pointerup", up);
        }
        window.addEventListener("pointermove", move);
        window.addEventListener("pointerup", up);
      };
    }

    var fieldDown = dragOn(field, function (e, r) {
      commit({ h: hsv.h, s: clamp((e.clientX - r.left) / r.width, 0, 1), v: clamp(1 - (e.clientY - r.top) / r.height, 0, 1) });
    });
    var stripDown = dragOn(strip, function (e, r) {
      commit({ h: clamp((e.clientX - r.left) / r.width, 0, 1) * 359.99, s: hsv.s, v: hsv.v });
    });

    function fieldKey(e) {
      var ds = { ArrowLeft: -1, ArrowRight: 1, h: -1, l: 1 }[e.key];
      var dv = { ArrowUp: 1, ArrowDown: -1, k: 1, j: -1 }[e.key];
      if (ds == null && dv == null) return;
      e.preventDefault();
      if (e.shiftKey && ds != null) {
        commit({ h: (hsv.h + ds * 15 + 360) % 360, s: hsv.s, v: hsv.v });
        return;
      }
      commit({ h: hsv.h, s: clamp(hsv.s + (ds || 0) / (fieldCols - 1), 0, 1), v: clamp(hsv.v + (dv || 0) / (fieldRows - 1), 0, 1) });
    }
    function stripKey(e) {
      var d = { ArrowLeft: -1, ArrowRight: 1, h: -1, l: 1 }[e.key];
      if (!d) return;
      e.preventDefault();
      commit({ h: (hsv.h + d * (e.shiftKey ? 30 : 360 / fieldCols) + 360) % 360, s: hsv.s, v: hsv.v });
    }

    var rgb = hexToRgb(hex);
    var hueHex = rgbToHex(hsvToRgb({ h: hsv.h, s: 1, v: 1 }));
    var swatches = props.swatches || DEFAULT_SWATCHES;
    function setChannel(k) {
      return function (n) {
        var next = { r: rgb.r, g: rgb.g, b: rgb.b };
        next[k] = n;
        setHex(rgbToHex(next));
      };
    }
    return h(
      "div",
      { className: cx("tui-color", props.className), style: props.style },
      h(
        "div",
        { className: "tui-row tui-gap-col-2" },
        h(
          "div",
          { className: "tui-col" },
          h(
            "div",
            {
              className: "tui-color__field",
              ref: field,
              tabIndex: 0,
              role: "slider",
              "aria-label": "Saturation and brightness",
              "aria-valuetext": Math.round(hsv.s * 100) + "% saturation, " + Math.round(hsv.v * 100) + "% brightness",
              onPointerDown: fieldDown,
              onKeyDown: fieldKey,
              style: { width: fw + "px", height: fh + "px", background: "linear-gradient(to top, #000, rgba(0,0,0,0)), linear-gradient(to right, #fff, " + hueHex + ")" }
            },
            h("span", {
              className: "tui-color__cursor",
              style: { transform: "translate(" + (hsv.s * (fw - CW)) + "px, " + ((1 - hsv.v) * (fh - CH)) + "px)", borderColor: hsv.v > 0.55 && hsv.s < 0.5 ? "#171717" : "#ffffff" }
            })
          ),
          h(
            "div",
            {
              className: "tui-color__hue",
              ref: strip,
              tabIndex: 0,
              role: "slider",
              "aria-label": "Hue",
              "aria-valuenow": Math.round(hsv.h),
              "aria-valuemin": 0,
              "aria-valuemax": 360,
              onPointerDown: stripDown,
              onKeyDown: stripKey,
              style: { width: fw + "px" }
            },
            h("span", { className: "tui-color__hue-knob", style: { transform: "translateX(" + (hsv.h / 360) * (fw - CW) + "px)" } })
          )
        ),
        h(
          "div",
          { className: "tui-col tui-color__side" },
          h(
            "div",
            { className: "tui-color__preview", "aria-hidden": true },
            h("span", { style: { background: hex } }),
            h("span", { style: { background: props.original || hex } })
          ),
          h("div", { className: "tui-color__preview-labels" }, h("span", null, "new"), h("span", { className: "tui-t-muted" }, props.original ? "old" : "")),
          h("div", { style: { height: CH } }),
          h(
            "div",
            { className: "tui-row" },
            h("span", { className: "tui-t-muted", style: { whiteSpace: "pre" } }, "hex "),
            h(TextInput, {
              prompt: "",
              cols: 8,
              value: draft[0] != null ? draft[0] : hex,
              label: "Hex colour",
              onChange: function (v) {
                draft[1](v);
                if (hexToRgb(v)) {
                  setHex(v);
                  draft[1](null);
                }
              }
            })
          ),
          ["r", "g", "b"].map(function (k) {
            return h(
              "div",
              { key: k, className: "tui-line" },
              h("span", { className: "tui-t-muted" }, k + "   "),
              h(SpinBox, { value: rgb[k], min: 0, max: 255, cols: 3, label: k.toUpperCase(), onChange: setChannel(k) })
            );
          })
        )
      ),
      swatches.length
        ? h(
            "div",
            { className: "tui-color__swatches", role: "listbox", "aria-label": "Swatches" },
            swatches.map(function (s, i) {
              var bg = colorValue(s);
              return h("button", {
                key: s + i,
                type: "button",
                role: "option",
                "aria-label": s,
                title: s,
                className: cx("tui-color__swatch", cssColorToHex(s) === hex && "tui-color__swatch--on"),
                style: { background: bg },
                onClick: function (e) {
                  var resolved = cssColorToHex(getComputedStyle(e.currentTarget).backgroundColor);
                  if (resolved) setHex(resolved);
                }
              });
            })
          )
        : null
    );
  }

  function ColorDialog(props) {
    var working = useState(props.value || "#7571f9");
    useEffect(function () {
      if (props.open !== false) working[1](props.value || "#7571f9");
    }, [props.open, props.value]);
    return h(
      Dialog,
      {
        open: props.open,
        inline: props.inline,
        title: props.title || "Select colour",
        onClose: props.onCancel,
        cols: 58,
        actions: [
          h(Button, { key: "ok", focused: true, onClick: function () { if (props.onAccept) props.onAccept(working[0]); } }, "OK"),
          h(Button, { key: "cancel", onClick: props.onCancel }, "Cancel")
        ]
      },
      h(ColorPicker, { value: working[0], onChange: working[1], original: props.value, swatches: props.swatches })
    );
  }

  // File system adapters: anything with list(path) returning entries, or a promise of them.
  function createMemoryFS(tree) {
    function find(path) {
      var parts = String(path || "/").split("/").filter(Boolean);
      var node = tree;
      for (var i = 0; i < parts.length; i++) {
        if (!node || typeof node !== "object" || node.__file) return null;
        node = node[parts[i]];
      }
      return node;
    }
    return {
      list: function (path) {
        var node = find(path);
        if (!node || node.__file) return [];
        return Object.keys(node).map(function (name) {
          var v = node[name];
          var isFile = v && v.__file;
          return {
            name: name,
            type: isFile ? "file" : "dir",
            size: isFile ? v.size || 0 : null,
            modified: isFile ? v.modified || "" : (v && v.__modified) || ""
          };
        }).filter(function (e) { return e.name.indexOf("__") !== 0; });
      }
    };
  }

  function joinPath(a, b) {
    if (b == null) return a;
    return (a === "/" ? "" : a.replace(/\/$/, "")) + "/" + b;
  }

  function parentPath(p) {
    var parts = p.split("/").filter(Boolean);
    parts.pop();
    return "/" + parts.join("/");
  }

  function globToRegExp(g) {
    return new RegExp("^" + g.replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".") + "$", "i");
  }

  function humanSize(n) {
    if (n == null) return "";
    if (n < 1024) return n + " B";
    var u = ["KB", "MB", "GB", "TB"];
    var i = -1;
    do {
      n /= 1024;
      i++;
    } while (n >= 1024 && i < u.length - 1);
    return (n < 10 ? n.toFixed(1) : Math.round(n)) + " " + u[i];
  }

  function FileDialog(props) {
    var mode = props.mode || "open";
    var fs = props.fs;
    var home = props.home || "/";
    var pathSt = useState(props.defaultPath || home);
    var path = pathSt[0];
    var history = useRef({ back: [], fwd: [] });
    var entries = useState([]);
    var loading = useState(false);
    var cursor = useState(0);
    var chosen = useState([]);
    var sort = useState({ key: "name", dir: 1 });
    var filters = props.filters && props.filters.length ? props.filters : [{ label: "All files", patterns: ["*"] }];
    var filterIdx = useState(0);
    var name = useState(props.defaultName || "");
    var list = useRef(null);
    var typed = useRef({ text: "", at: 0 });

    useEffect(function () {
      var alive = true;
      loading[1](true);
      Promise.resolve(fs ? fs.list(path) : []).then(function (res) {
        if (!alive) return;
        entries[1](res || []);
        loading[1](false);
        cursor[1](0);
        chosen[1]([]);
      }, function () {
        if (!alive) return;
        entries[1]([]);
        loading[1](false);
      });
      return function () { alive = false; };
    }, [path, fs]);

    var pats = filters[filterIdx[0]].patterns.map(globToRegExp);
    var shown = entries[0].filter(function (e) {
      if (e.type === "dir") return true;
      if (mode === "directory") return false;
      if (!props.showHidden && e.name.charAt(0) === ".") return false;
      return pats.some(function (re) { return re.test(e.name); });
    }).filter(function (e) {
      return props.showHidden || e.name.charAt(0) !== ".";
    });
    shown.sort(function (a, b) {
      if (a.type !== b.type) return a.type === "dir" ? -1 : 1;
      var k = sort[0].key;
      var av = k === "size" ? a.size || 0 : k === "modified" ? a.modified || "" : a.name.toLowerCase();
      var bv = k === "size" ? b.size || 0 : k === "modified" ? b.modified || "" : b.name.toLowerCase();
      return (av < bv ? -1 : av > bv ? 1 : 0) * sort[0].dir;
    });

    function go(p, fromHistory) {
      if (p === path) return;
      if (!fromHistory) {
        history.current.back.push(path);
        history.current.fwd = [];
      }
      pathSt[1](p);
      if (props.onNavigate) props.onNavigate(p);
    }
    function back() {
      var b = history.current.back.pop();
      if (b == null) return;
      history.current.fwd.push(path);
      go(b, true);
    }
    function forward() {
      var f = history.current.fwd.pop();
      if (f == null) return;
      history.current.back.push(path);
      go(f, true);
    }
    function accept(pathsOverride) {
      var out = pathsOverride;
      if (!out) {
        if (mode === "save") {
          if (!name[0]) return;
          out = [joinPath(path, name[0])];
        } else if (mode === "directory") {
          var cur = shown[cursor[0]];
          out = [cur && cur.type === "dir" && chosen[0].length ? joinPath(path, cur.name) : path];
        } else {
          var picks = chosen[0].length ? chosen[0] : shown[cursor[0]] && shown[cursor[0]].type === "file" ? [shown[cursor[0]].name] : [];
          if (!picks.length) return;
          out = picks.map(function (n) { return joinPath(path, n); });
        }
      }
      if (props.onAccept) props.onAccept(mode === "openMultiple" ? out : out[0]);
    }
    function activate(i) {
      var e = shown[i];
      if (!e) return;
      if (e.type === "dir") go(joinPath(path, e.name));
      else accept([joinPath(path, e.name)]);
    }
    function pick(i, ev) {
      cursor[1](i);
      var e = shown[i];
      if (!e) return;
      if (mode === "save" && e.type === "file") name[1](e.name);
      if (mode === "openMultiple" && ev && (ev.ctrlKey || ev.metaKey)) {
        var has = chosen[0].indexOf(e.name) !== -1;
        chosen[1](has ? chosen[0].filter(function (n) { return n !== e.name; }) : chosen[0].concat([e.name]));
      } else if (mode === "openMultiple" && ev && ev.shiftKey && chosen[0].length) {
        var anchor = shown.findIndex(function (x) { return x.name === chosen[0][chosen[0].length - 1]; });
        var lo = Math.min(anchor, i);
        var hi = Math.max(anchor, i);
        chosen[1](shown.slice(lo, hi + 1).filter(function (x) { return x.type === "file"; }).map(function (x) { return x.name; }));
      } else {
        chosen[1](e.type === "file" || mode === "directory" ? [e.name] : []);
      }
    }
    function onKey(e) {
      var k = e.key;
      if (k === "ArrowDown" || k === "j") { e.preventDefault(); pick(Math.min(shown.length - 1, cursor[0] + 1), e); }
      else if (k === "ArrowUp" || k === "k") {
        e.preventDefault();
        if (e.altKey) go(parentPath(path));
        else pick(Math.max(0, cursor[0] - 1), e);
      } else if (k === "Home") { e.preventDefault(); pick(0); }
      else if (k === "End") { e.preventDefault(); pick(shown.length - 1); }
      else if (k === "Enter") { e.preventDefault(); activate(cursor[0]); }
      else if (k === "Backspace" || (k === "ArrowLeft" && e.altKey)) { e.preventDefault(); if (k === "Backspace") go(parentPath(path)); else back(); }
      else if (k === "ArrowRight" && e.altKey) { e.preventDefault(); forward(); }
      else if (k === " " && mode === "openMultiple") {
        e.preventDefault();
        var en = shown[cursor[0]];
        if (en && en.type === "file") pick(cursor[0], { ctrlKey: true });
      } else if (k.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
        var now = Date.now();
        typed.current.text = now - typed.current.at < 700 ? typed.current.text + k.toLowerCase() : k.toLowerCase();
        typed.current.at = now;
        var hit = shown.findIndex(function (x) { return x.name.toLowerCase().indexOf(typed.current.text) === 0; });
        if (hit >= 0) pick(hit);
      }
    }

    var crumbs = path.split("/").filter(Boolean);
    var nameCols = (props.cols || 72) - 16 - 2 - 10 - 12 - 6;
    var listRows = props.rows || 10;
    var places = props.places || [{ label: "Home", path: home }];
    function sortBy(k) {
      sort[1]({ key: k, dir: sort[0].key === k ? -sort[0].dir : 1 });
    }
    function head(k, label, width, align) {
      var arrow = sort[0].key === k ? (sort[0].dir > 0 ? "▴" : "▾") : " ";
      return h(
        "button",
        { type: "button", tabIndex: -1, "aria-label": label + (sort[0].key === k ? (sort[0].dir > 0 ? ", sorted ascending" : ", sorted descending") : ""), className: cx("tui-files__head", sort[0].key === k && "tui-files__head--on"), onClick: function () { sortBy(k); }, style: { width: cols(width) } },
        align === "right" ? arrow + pad(label, width - 1, "right") : pad(label, width - 1) + arrow
      );
    }
    var acceptLabel = props.acceptLabel || (mode === "save" ? "Save" : mode === "directory" ? "Choose" : "Open");

    var body = h(
      "div",
      { className: "tui-files", style: { width: cols((props.cols || 72) - 6) } },
      h(
        "div",
        { className: "tui-files__bar" },
        h("button", { type: "button", className: "tui-files__nav", "aria-label": "Back", disabled: !history.current.back.length, onClick: back }, "◂"),
        h("button", { type: "button", className: "tui-files__nav", "aria-label": "Forward", disabled: !history.current.fwd.length, onClick: forward }, "▸"),
        h("button", { type: "button", className: "tui-files__nav", "aria-label": "Up", disabled: path === "/", onClick: function () { go(parentPath(path)); } }, "↑"),
        h("span", null, " "),
        h("button", { type: "button", className: "tui-files__crumb", onClick: function () { go("/"); } }, "/"),
        crumbs.map(function (cpart, i) {
          var p = "/" + crumbs.slice(0, i + 1).join("/");
          return h(
            React.Fragment,
            { key: p },
            i ? h("span", { className: "tui-t-faint" }, "/") : null,
            h("button", { type: "button", className: cx("tui-files__crumb", i === crumbs.length - 1 && "tui-files__crumb--here"), onClick: function () { go(p); } }, cpart)
          );
        }),
        loading[0] ? h("span", { className: "tui-files__loading" }, " ", h(Spinner, { kind: "line", tone: "muted" })) : null
      ),
      h(
        "div",
        { className: "tui-row", style: { marginTop: CH } },
        h(
          "div",
          { className: "tui-files__places", style: { width: cols(14) } },
          h(Text, { block: true, tone: "muted" }, "Places"),
          places.map(function (pl) {
            return h(
              "button",
              { key: pl.path, type: "button", className: cx("tui-files__place", path === pl.path && "tui-files__place--on"), onClick: function () { go(pl.path); } },
              (pl.path === home ? "⌂ " : "  ") + pl.label
            );
          })
        ),
        h(Rule, { orientation: "vertical", rows: listRows + 1 }),
        h(
          "div",
          { className: "tui-files__main" },
          h(
            "div",
            { className: "tui-files__heads" },
            h("span", { style: { display: "inline-block", width: cols(1) } }),
            head("name", "Name", nameCols),
            head("size", "Size", 10, "right"),
            h("span", null, "  "),
            head("modified", "Modified", 12)
          ),
          h(
            "div",
            {
              className: "tui-files__list",
              ref: list,
              tabIndex: 0,
              role: "listbox",
              "aria-multiselectable": mode === "openMultiple",
              "aria-label": "Files in " + path,
              onKeyDown: onKey,
              style: { height: rows(listRows) }
            },
            h("span", { className: "tui-files__bar-hl", "aria-hidden": true, style: { transform: "translateY(" + cursor[0] * CH + "px)", opacity: shown.length ? 1 : 0 } }),
            h(
              "div",
              { key: path, className: "tui-files__rows" },
              shown.length
                ? shown.map(function (e, i) {
                    var on = chosen[0].indexOf(e.name) !== -1;
                    return h(
                      "div",
                      {
                        key: e.name,
                        role: "option",
                        "aria-selected": on,
                        className: cx("tui-files__row", e.type === "dir" && "tui-files__row--dir", i === cursor[0] && "tui-files__row--cursor", on && "tui-files__row--chosen"),
                        onClick: function (ev) { pick(i, ev); list.current.focus(); },
                        onDoubleClick: function () { activate(i); }
                      },
                      h("span", { className: "tui-files__mark", "aria-hidden": true }, mode === "openMultiple" && on ? "✓" : " "),
                      h("span", { style: { display: "inline-block", width: cols(nameCols) } }, pad(e.name + (e.type === "dir" ? "/" : ""), nameCols)),
                      h("span", { className: "tui-files__size" }, pad(e.type === "dir" ? "" : humanSize(e.size), 10, "right")),
                      h("span", null, "  "),
                      h("span", { className: "tui-files__date" }, pad(e.modified || "", 12))
                    );
                  })
                : h(Text, { block: true, tone: "faint" }, loading[0] ? "" : " (empty)")
            )
          )
        )
      ),
      h(
        "div",
        { className: "tui-files__foot" },
        mode === "save"
          ? h(
              "div",
              { className: "tui-line" },
              h("span", { className: "tui-t-muted" }, pad("Name", 8)),
              h(TextInput, { prompt: "", value: name[0], cols: 30, label: "File name", onChange: function (v) { name[1](v); } })
            )
          : h(
              "div",
              { className: "tui-line" },
              h("span", { className: "tui-t-muted" }, pad("Selected", 9)),
              h("span", null, mode === "directory" ? path : chosen[0].join(", ") || "none")
            ),
        mode !== "directory"
          ? h(
              "div",
              { className: "tui-line" },
              h("span", { className: "tui-t-muted" }, pad("Type", 9)),
              h(ComboBox, {
                cols: 30,
                label: "File type",
                value: filterIdx[0],
                onChange: filterIdx[1],
                options: filters.map(function (f, i) { return { label: f.label + " (" + f.patterns.join(" ") + ")", value: i }; })
              })
            )
          : null
      )
    );

    if (props.embedded) return body;
    return h(
      Dialog,
      {
        open: props.open,
        inline: props.inline,
        title: props.title || (mode === "save" ? "Save as" : mode === "directory" ? "Choose folder" : "Open"),
        onClose: props.onCancel,
        cols: props.cols || 72,
        actions: [
          h(Button, { key: "ok", focused: true, onClick: function () { accept(); } }, acceptLabel),
          h(Button, { key: "cancel", onClick: props.onCancel }, "Cancel")
        ]
      },
      body
    );
  }


  // Docking: panels live in left, right, bottom and center regions as tabs, or float as Windows.
  var DOCK_SIDES = ["left", "right", "bottom", "center"];
  var DOCK_DEFAULT_SIZE = { left: 26, right: 30, bottom: 8 };

  function normalizeDock(raw, panels) {
    raw = raw || {};
    var known = {};
    panels.forEach(function (p) { known[p.id] = true; });
    var out = { floating: [] };
    DOCK_SIDES.forEach(function (side) {
      var r = raw[side] || {};
      var ids = (r.panels || []).filter(function (id) { return known[id]; });
      out[side] = {
        panels: ids,
        active: ids.indexOf(r.active) !== -1 ? r.active : ids[0] || null,
        size: r.size || DOCK_DEFAULT_SIZE[side] || 0
      };
    });
    out.floating = (raw.floating || []).filter(function (f) { return known[f.id]; });
    return out;
  }

  function withoutPanel(l, id) {
    var out = { floating: l.floating.filter(function (f) { return f.id !== id; }) };
    DOCK_SIDES.forEach(function (side) {
      var ids = l[side].panels.filter(function (x) { return x !== id; });
      out[side] = { panels: ids, active: l[side].active === id ? ids[0] || null : l[side].active, size: l[side].size };
    });
    return out;
  }

  function DockArea(props) {
    var panels = props.panels || [];
    var byId = {};
    panels.forEach(function (p) { byId[p.id] = p; });
    var initial = props.defaultLayout || { center: { panels: panels.map(function (p) { return p.id; }) } };
    var c = useControlled(props.layout, initial);
    var layout = normalizeDock(c[0], panels);
    var root = useRef(null);
    var regionEls = useRef({});
    var drag = useState(null);
    var size = useState(null);

    function commit(next) {
      if (!c[2]) c[1](next);
      if (props.onLayoutChange) props.onLayoutChange(next);
    }

    function dock(id, side) {
      var l = withoutPanel(layout, id);
      l[side] = { panels: l[side].panels.concat([id]), active: id, size: l[side].size };
      commit(l);
    }

    function floatPanel(id, x, y) {
      var l = withoutPanel(layout, id);
      var p = byId[id] || {};
      var w = p.floatCols || 34;
      var hgt = p.floatRows || 10;
      var r = root.current ? root.current.getBoundingClientRect() : { width: 800, height: 400 };
      var cx0 = x == null ? Math.floor((r.width / CW - w) / 2) : x;
      var cy0 = y == null ? Math.floor((r.height / CH - hgt) / 2) : y;
      l.floating = l.floating.concat([{ id: id, x: Math.max(0, cx0), y: Math.max(0, cy0), cols: w, rows: hgt }]);
      commit(l);
    }

    function closePanel(id) {
      commit(withoutPanel(layout, id));
      if (props.onClose) props.onClose(id);
    }

    function activate(side, id) {
      var l = merge(layout, {});
      l[side] = merge(layout[side], { active: id });
      commit(l);
    }

    function relRect(el) {
      var r = root.current.getBoundingClientRect();
      var e = el.getBoundingClientRect();
      return { x: e.left - r.left, y: e.top - r.top, w: e.width, h: e.height };
    }

    // Where a drop would land: an edge docks to that side, a region's title row tabs into it.
    function targetAt(clientX, clientY) {
      var el = root.current;
      if (!el) return null;
      var r = el.getBoundingClientRect();
      var x = clientX - r.left;
      var y = clientY - r.top;
      if (x < 0 || y < 0 || x > r.width || y > r.height) return null;
      var ex = 5 * CW;
      var ey = 3 * CH;
      function zone(side) {
        var reg = regionEls.current[side];
        if (layout[side].panels.length && reg) return relRect(reg);
        var s = DOCK_DEFAULT_SIZE[side];
        if (side === "left") return { x: 0, y: 0, w: s * CW, h: r.height - (layout.bottom.panels.length ? layout.bottom.size * CH + CH : 0) };
        if (side === "right") return { x: r.width - s * CW, y: 0, w: s * CW, h: r.height - (layout.bottom.panels.length ? layout.bottom.size * CH + CH : 0) };
        return { x: 0, y: r.height - s * CH, w: r.width, h: s * CH };
      }
      if (x < ex) return { side: "left", rect: zone("left") };
      if (x > r.width - ex) return { side: "right", rect: zone("right") };
      if (y > r.height - ey) return { side: "bottom", rect: zone("bottom") };
      for (var i = 0; i < DOCK_SIDES.length; i++) {
        var side = DOCK_SIDES[i];
        var reg = regionEls.current[side];
        if (!reg) continue;
        var rr = relRect(reg);
        var inRegion = x >= rr.x && x <= rr.x + rr.w && y >= rr.y && y <= rr.y + rr.h;
        if (!inRegion) continue;
        if (!layout[side].panels.length && side === "center") return { side: "center", rect: rr };
        if (layout[side].panels.length && y <= rr.y + 2 * CH) return { side: side, rect: rr };
      }
      return null;
    }

    function startTabDrag(id, side, e) {
      if (e.button !== 0) return;
      var sx = e.clientX;
      var sy = e.clientY;
      var started = false;
      function move(ev) {
        if (!started && Math.abs(ev.clientX - sx) + Math.abs(ev.clientY - sy) < 5) return;
        started = true;
        var r = root.current.getBoundingClientRect();
        drag[1]({ id: id, from: side, x: ev.clientX - r.left, y: ev.clientY - r.top, target: targetAt(ev.clientX, ev.clientY) });
      }
      function up(ev) {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        if (!started) {
          activate(side, id);
          return;
        }
        var t = targetAt(ev.clientX, ev.clientY);
        drag[1](null);
        if (t) {
          if (t.side !== side || layout[side].panels.length > 1) dock(id, t.side);
        } else {
          var r = root.current.getBoundingClientRect();
          floatPanel(id, Math.round((ev.clientX - r.left) / CW) - 4, Math.max(0, Math.round((ev.clientY - r.top) / CH)));
        }
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }

    function startResize(side, e) {
      if (e.button !== 0) return;
      e.preventDefault();
      var r = root.current.getBoundingClientRect();
      function measure(ev) {
        if (side === "left") return ev.clientX - r.left;
        if (side === "right") return r.right - ev.clientX;
        return r.bottom - ev.clientY;
      }
      var unit = side === "bottom" ? CH : CW;
      function move(ev) {
        size[1]({ side: side, px: clamp(measure(ev) - unit / 2, 8 * unit, (side === "bottom" ? r.height / 2 : r.width / 2)) });
      }
      function up(ev) {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        var n = Math.round(clamp(measure(ev) - unit / 2, 8 * unit, (side === "bottom" ? r.height / 2 : r.width / 2)) / unit);
        size[1](null);
        var l = merge(layout, {});
        l[side] = merge(layout[side], { size: n });
        commit(l);
      }
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
    }

    function tabKey(id, side, e) {
      if (!e.altKey) {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          activate(side, id);
        }
        return;
      }
      var to = { ArrowLeft: "left", ArrowRight: "right", ArrowDown: "bottom", ArrowUp: "center" }[e.key];
      if (to) {
        e.preventDefault();
        dock(id, to);
      } else if (e.key === "f" || e.key === "F") {
        e.preventDefault();
        floatPanel(id);
      } else if ((e.key === "w" || e.key === "W") && byId[id].closable !== false) {
        e.preventDefault();
        closePanel(id);
      }
    }

    function sidePx(side) {
      if (!layout[side].panels.length) return 0;
      if (size[0] && size[0].side === side) return size[0].px;
      return layout[side].size * (side === "bottom" ? CH : CW);
    }

    function region(side, area) {
      var reg = layout[side];
      if (!reg.panels.length && side !== "center") return null;
      var activeId = reg.active;
      var active = byId[activeId];
      return h(
        "div",
        {
          key: side,
          className: cx("tui-dock__region", "tui-dock__region--" + side, !reg.panels.length && "tui-dock__region--empty"),
          ref: function (el) { regionEls.current[side] = el; },
          style: { gridArea: area }
        },
        reg.panels.length
          ? h(
              "div",
              { className: "tui-dock__tabs", role: "tablist" },
              reg.panels.map(function (id) {
                var p = byId[id];
                return h(
                  "button",
                  {
                    key: id,
                    type: "button",
                    role: "tab",
                    "aria-selected": id === activeId,
                    title: "Drag to dock or float. Alt+arrows dock, Alt+F floats.",
                    className: cx("tui-dock__tab", id === activeId && "tui-dock__tab--on", drag[0] && drag[0].id === id && "tui-dock__tab--dragging"),
                    onPointerDown: function (e) { startTabDrag(id, side, e); },
                    onKeyDown: function (e) { tabKey(id, side, e); }
                  },
                  p.title
                );
              })
            )
          : null,
        active
          ? h(
              "span",
              { className: "tui-dock__tools" },
              h("button", { type: "button", className: "tui-dock__tool", "aria-label": "Float " + active.title, title: "Float", onClick: function () { floatPanel(activeId); } }, "⊡"),
              active.closable !== false
                ? h("button", { type: "button", className: "tui-dock__tool tui-dock__tool--close", "aria-label": "Close " + active.title, title: "Close", onClick: function () { closePanel(activeId); } }, "×")
                : null
            )
          : null,
        active ? h("div", { key: activeId, className: "tui-dock__body", role: "tabpanel" }, active.content) : h("div", { className: "tui-dock__empty" }, props.emptyText || "Drop a panel here")
      );
    }

    var L = sidePx("left");
    var R = sidePx("right");
    var B = sidePx("bottom");
    var hasL = layout.left.panels.length > 0;
    var hasR = layout.right.panels.length > 0;
    var hasB = layout.bottom.panels.length > 0;
    var grid = {
      gridTemplateColumns: L + "px " + (hasL ? CW : 0) + "px minmax(0, 1fr) " + (hasR ? CW : 0) + "px " + R + "px",
      gridTemplateRows: "minmax(0, 1fr) " + (hasB ? CH : 0) + "px " + B + "px"
    };
    var d = drag[0];
    var floatDrag = useState(null);
    var t = d ? d.target : floatDrag[0];

    return h(
      Desktop,
      { cols: props.cols, rows: props.rows, pattern: false, className: cx("tui-dockhost", props.className), style: props.style },
      h(
        "div",
        { className: cx("tui-dock", (d || floatDrag[0] !== null) && "tui-dock--dragging", size[0] && "tui-dock--resizing"), ref: root, style: grid },
        region("left", "1 / 1 / 2 / 2"),
        hasL ? h("div", { className: "tui-dock__handle tui-dock__handle--v", style: { gridArea: "1 / 2 / 2 / 3" }, onPointerDown: function (e) { startResize("left", e); } }) : null,
        region("center", "1 / 3 / 2 / 4"),
        hasR ? h("div", { className: "tui-dock__handle tui-dock__handle--v", style: { gridArea: "1 / 4 / 2 / 5" }, onPointerDown: function (e) { startResize("right", e); } }) : null,
        region("right", "1 / 5 / 2 / 6"),
        hasB ? h("div", { className: "tui-dock__handle tui-dock__handle--h", style: { gridArea: "2 / 1 / 3 / 6" }, onPointerDown: function (e) { startResize("bottom", e); } }) : null,
        region("bottom", "3 / 1 / 4 / 6")
      ),
      layout.floating.map(function (f) {
        var p = byId[f.id];
        return h(
          Window,
          {
            key: f.id,
            id: "dock-" + f.id,
            title: p.title,
            x: f.x,
            y: f.y,
            cols: f.cols,
            rows: f.rows,
            focused: true,
            closable: p.closable !== false,
            onClose: function () { closePanel(f.id); },
            onMove: function (x, y) {
              var l = merge(layout, {});
              l.floating = layout.floating.map(function (g) { return g.id === f.id ? merge(g, { x: x, y: y }) : g; });
              commit(l);
            },
            onResize: function (w, hh) {
              var l = merge(layout, {});
              l.floating = layout.floating.map(function (g) { return g.id === f.id ? merge(g, { cols: w, rows: hh }) : g; });
              commit(l);
            },
            onDragMove: function (ev) { floatDrag[1](targetAt(ev.clientX, ev.clientY)); },
            onDragEnd: function (ev) {
              var tt = targetAt(ev.clientX, ev.clientY);
              floatDrag[1](null);
              if (tt) {
                dock(f.id, tt.side);
                return true;
              }
              return false;
            }
          },
          p.content
        );
      }),
      t
        ? h("div", { className: "tui-dock__target", "aria-hidden": true, style: { left: t.rect.x + "px", top: t.rect.y + "px", width: t.rect.w + "px", height: t.rect.h + "px" } }, h("span", { className: "tui-dock__target-label" }, "dock " + t.side))
        : null,
      d
        ? h(
            "div",
            { className: cx("tui-dock__ghost", !d.target && "tui-dock__ghost--float"), "aria-hidden": true, style: { left: d.x - 4 * CW + "px", top: d.y - CH / 2 + "px" } },
            h("span", { className: "tui-dock__ghost-title" }, byId[d.id].title),
            h("span", { className: "tui-dock__ghost-hint" }, d.target ? "" : "float")
          )
        : null
    );
  }

  /* ------------------------------------------------------------------
   * Mobile. Same 9 x 18 grid, same one size. Touch rows are three rows
   * tall with text on the middle row, so every tap target is 54px.
   * ------------------------------------------------------------------ */

  // Keeps an overlay mounted through its exit animation.
  function useMobilePresence(open, ms) {
    var mounted = useState(open);
    var closing = useState(false);
    useEffect(function () {
      if (open) {
        mounted[1](true);
        closing[1](false);
        return undefined;
      }
      if (!mounted[0]) return undefined;
      closing[1](true);
      var id = setTimeout(function () {
        mounted[1](false);
        closing[1](false);
      }, reducedMotion() ? 0 : ms);
      return function () { clearTimeout(id); };
    }, [open]);
    return [mounted[0] || open, closing[0]];
  }

  function MobileScreen(props) {
    var p = props.pad || [1, 2];
    var body = useRef(null);
    var pull = useState(0);
    var busy = useState(false);
    var back = useState(null);
    var from = useState(0);
    var refresh = useRef(null);
    var goBack = useRef(null);
    refresh.current = props.onRefresh;
    goBack.current = props.onBack;
    var limit = 5 * CH;
    usePullDown(body, !!props.onRefresh, {
      ready: function () { return !busy[0]; },
      move: function (dy) { pull[1](Math.min(dy * 0.5, limit)); },
      end: function (dy, v, cancelled) {
        if (cancelled || Math.min(dy * 0.5, limit) < 3 * CH) return pull[1](0);
        busy[1](true);
        pull[1](3 * CH);
        function done() {
          busy[1](false);
          pull[1](0);
        }
        Promise.resolve().then(function () { return refresh.current && refresh.current(); }).then(done, done);
      }
    });
    var edge = useHDrag({
      dir: 1,
      accept: function (e) {
        if (!goBack.current || e.pointerType === "mouse" || !body.current) return false;
        return e.clientX - body.current.getBoundingClientRect().left <= 2 * CW;
      },
      move: function (dx) { back[1](Math.max(0, dx)); },
      end: function (dx, v, cancelled) {
        var w = body.current ? body.current.clientWidth : 360;
        back[1](null);
        if (cancelled || !(dx > w / 3 || v > 0.5)) return;
        from[1](Math.max(0, dx));
        setTimeout(function () { from[1](0); }, 600);
        goBack.current();
      }
    });
    var style = merge(
      {
        width: props.cols ? cols(props.cols) : undefined,
        height: props.rows ? rows(props.rows) : undefined
      },
      props.style
    );
    var pulled = pull[0];
    var dx = back[0];
    var label = busy[0] ? null : pulled >= 3 * CH ? "↑ release to refresh" : "↓ pull to refresh";
    return h(
      "div",
      { className: cx("tui-screen", "tui-mobile", props.device && "tui-mobile--device", props.className), style: style },
      props.header ? h("div", { className: "tui-mobile__header" }, props.header) : null,
      h(
        "div",
        {
          ref: body,
          className: cx("tui-mobile__body", props.onBack && "tui-mobile__body--edge"),
          style: { padding: rows(p[0]) + " " + cols(p[1]) },
          onPointerDown: edge.onPointerDown,
          onPointerMove: edge.onPointerMove,
          onPointerUp: edge.onPointerUp,
          onPointerCancel: edge.onPointerCancel
        },
        props.onRefresh && (pulled || busy[0])
          ? h(
              "div",
              { className: cx("tui-ptr", pulled >= 3 * CH && "tui-ptr--ready"), style: { height: pulled + "px" }, role: busy[0] ? "status" : undefined },
              busy[0] ? h(Spinner, { label: props.refreshLabel || "refreshing" }) : h("span", { "aria-hidden": true }, label)
            )
          : null,
        h(
          "div",
          {
            className: cx("tui-mobile__content", (pulled && !busy[0]) || dx != null ? "tui-mobile__content--drag" : null),
            style: {
              transform: dx ? "translateX(" + dx + "px)" : pulled ? "translateY(" + pulled + "px)" : undefined,
              "--tui-m-from": from[0] ? from[0] + "px" : undefined
            }
          },
          props.children
        )
      ),
      props.footer ? h("div", { className: "tui-mobile__footer" }, props.footer) : null,
      props.overlay || null
    );
  }

  function AppBar(props) {
    var back = props.back;
    var backLabel = typeof back === "string" ? back : "back";
    var actions = props.actions || [];
    return h(
      "header",
      { className: cx("tui-appbar", props.className), style: props.style },
      h(
        "div",
        { className: "tui-appbar__row" },
        back
          ? h("button", { type: "button", className: "tui-appbar__back", onClick: props.onBack, "aria-label": "Back to " + backLabel }, h("span", { className: "tui-appbar__arrow" }, "← "), backLabel)
          : null,
        h("span", { className: "tui-appbar__title" }, props.title),
        h(
          "span",
          { className: "tui-appbar__actions" },
          actions.map(function (a, i) {
            return h(
              "button",
              { key: a.key || i, type: "button", className: cx("tui-appbar__action", a.tone && TONES[a.tone]), onClick: a.onClick, "aria-label": a.label, title: a.label },
              a.icon || a.label
            );
          })
        )
      ),
      props.children ? h("div", { className: "tui-appbar__extra" }, props.children) : null
    );
  }

  function TabBar(props) {
    var items = props.items || [];
    var st = useState(props.defaultActive || 0);
    var active = clamp(props.active == null ? st[0] : props.active, 0, Math.max(0, items.length - 1));
    var ref = useRef(null);
    function set(i, focus) {
      st[1](i);
      if (props.onChange && i !== active) props.onChange(i);
      if (focus && ref.current) {
        var b = ref.current.querySelectorAll(".tui-tabbar__item")[i];
        if (b) b.focus();
      }
    }
    function onKey(e) {
      var n = items.length;
      var next = null;
      if (e.key === "ArrowLeft" || e.key === "h") next = (active - 1 + n) % n;
      else if (e.key === "ArrowRight" || e.key === "l") next = (active + 1) % n;
      else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = n - 1;
      if (next == null) return;
      e.preventDefault();
      set(next, true);
    }
    return h(
      "nav",
      {
        ref: ref,
        className: cx("tui-tabbar", props.className),
        "aria-label": props.label || "Main",
        style: merge({ "--tui-n": items.length, "--tui-i": active }, props.style)
      },
      h("span", { className: "tui-tabbar__rail", "aria-hidden": true }),
      items.map(function (it, i) {
        var on = i === active;
        return h(
          "button",
          {
            key: it.key || i,
            type: "button",
            className: cx("tui-tabbar__item", on && "tui-tabbar__item--active"),
            "aria-current": on ? "page" : undefined,
            tabIndex: on ? 0 : -1,
            onClick: function () { set(i); },
            onKeyDown: onKey
          },
          h(
            "span",
            { className: "tui-tabbar__top" },
            h("span", { className: "tui-tabbar__icon", "aria-hidden": true }, it.icon || "•"),
            it.badge != null && it.badge !== false ? h("span", { className: "tui-tabbar__badge" }, String(it.badge)) : null
          ),
          h("span", { className: "tui-tabbar__label" }, it.label)
        );
      })
    );
  }

  function Cell(props) {
    if (props.actions && props.actions.length) return h(SwipeCell, props);
    var toggle = props.toggle;
    var isToggle = toggle != null;
    var tap = !!(props.onClick || props.href || isToggle);
    var tag = props.href ? "a" : tap ? "button" : "div";
    var chevron = props.chevron == null ? tap && !isToggle && !props.trailing && props.selected == null && props.checked == null : props.chevron;
    var selected = props.selected;
    var role = props.role || (isToggle ? "switch" : undefined);
    function click(e) {
      if (isToggle && props.onToggle) props.onToggle(!toggle);
      if (props.onClick) props.onClick(e);
    }
    return h(
      tag,
      {
        className: cx(
          "tui-cell",
          props.description && "tui-cell--two",
          tap && "tui-cell--tap",
          props.tone && "tui-cell--" + props.tone,
          selected && "tui-cell--selected",
          props.className
        ),
        type: tag === "button" ? "button" : undefined,
        href: props.href,
        onClick: tap ? click : undefined,
        disabled: tag === "button" ? props.disabled : undefined,
        role: role,
        "aria-checked": role === "switch" ? !!toggle : role === "menuitemradio" || role === "radio" ? !!selected : role === "menuitemcheckbox" || role === "checkbox" ? !!props.checked : undefined,
        style: props.style
      },
      props.icon ? h("span", { className: "tui-cell__icon", "aria-hidden": true }, props.icon) : null,
      h(
        "span",
        { className: "tui-cell__text" },
        h("span", { className: "tui-cell__title" }, props.title),
        props.description ? h("span", { className: "tui-cell__desc" }, props.description) : null
      ),
      props.value != null ? h("span", { className: "tui-cell__value" }, props.value) : null,
      selected != null ? h("span", { className: "tui-cell__check", "aria-hidden": true }, selected ? "✓" : " ") : null,
      props.checked != null ? h("span", { className: "tui-cell__check", "aria-hidden": true }, props.checked ? "✓" : " ") : null,
      isToggle
        ? h(
            "span",
            { className: cx("tui-cell__switch", toggle && "tui-cell__switch--on"), "aria-hidden": true },
            h("span", { className: "tui-cell__switch-word" }, toggle ? "on " : "off"),
            h("span", { className: "tui-cell__switch-track" }, "━━━━"),
            h("span", { className: "tui-cell__switch-knob" }, "█")
          )
        : null,
      props.trailing ? h("span", { className: "tui-cell__trailing" }, props.trailing) : null,
      chevron ? h("span", { className: "tui-cell__chevron", "aria-hidden": true }, "›") : null
    );
  }

  function CellGroup(props) {
    return h(
      "section",
      { className: cx("tui-cellgroup", props.className), style: props.style, "aria-label": typeof props.title === "string" ? props.title : undefined },
      h(Box, { variant: "rounded", title: props.title, titleColor: props.titleColor || "accent", block: true, padX: 0, padY: 0, className: "tui-cellgroup__box" }, props.children),
      props.footer ? h("div", { className: "tui-cellgroup__footer" }, props.footer) : null
    );
  }

  function SegmentedControl(props) {
    var options = props.options || [];
    var st = useState(props.defaultValue != null ? props.defaultValue : options.length ? options[0].value : null);
    var value = props.value === undefined ? st[0] : props.value;
    var idx = 0;
    for (var k = 0; k < options.length; k++) if (options[k].value === value) idx = k;
    var widest = 0;
    options.forEach(function (o) { widest = Math.max(widest, String(o.label).length); });
    var seg = widest + 4;
    var ref = useRef(null);
    function choose(i, focus) {
      var v = options[i].value;
      st[1](v);
      if (props.onChange && v !== value) props.onChange(v);
      if (focus && ref.current) ref.current.querySelectorAll(".tui-seg__item")[i].focus();
    }
    function onKey(e) {
      var n = options.length;
      var next = null;
      if (e.key === "ArrowLeft" || e.key === "ArrowUp" || e.key === "h") next = (idx - 1 + n) % n;
      else if (e.key === "ArrowRight" || e.key === "ArrowDown" || e.key === "l") next = (idx + 1) % n;
      else if (e.key === "Home") next = 0;
      else if (e.key === "End") next = n - 1;
      if (next == null) return;
      e.preventDefault();
      choose(next, true);
    }
    return h(
      "div",
      {
        ref: ref,
        role: "radiogroup",
        "aria-label": props.label,
        className: cx("tui-seg", props.block && "tui-seg--block", props.className),
        style: merge({ "--tui-n": options.length, "--tui-i": idx, "--tui-seg": cols(seg) }, props.style)
      },
      h("span", { className: "tui-seg__thumb", "aria-hidden": true }),
      options.map(function (o, i) {
        var on = i === idx;
        return h(
          "button",
          {
            key: String(o.value),
            type: "button",
            role: "radio",
            "aria-checked": on,
            tabIndex: on ? 0 : -1,
            className: cx("tui-seg__item", on && "tui-seg__item--on"),
            onClick: function () { choose(i); },
            onKeyDown: onKey
          },
          o.label
        );
      })
    );
  }

  function Sheet(props) {
    var open = props.open !== false;
    var pres = useMobilePresence(open, 220);
    var drag = useState(0);
    var dragging = useState(false);
    var panel = useRef(null);
    var start = useRef(null);
    var back = useRef(null);
    var bodyRef = useRef(null);
    var closeRef = useRef(null);
    closeRef.current = props.onClose;
    usePullDown(bodyRef, open && pres[0], {
      move: function (dy) {
        dragging[1](true);
        drag[1](dy);
      },
      end: function (dy, v, cancelled) {
        dragging[1](false);
        drag[1](0);
        if (!cancelled && (dy > 4 * CH || v > 0.6) && closeRef.current) closeRef.current();
      }
    });
    useEffect(function () {
      if (!open) return undefined;
      back.current = document.activeElement;
      if (panel.current && props.autoFocus !== false) panel.current.focus({ preventScroll: true });
      function onKey(e) {
        if (e.key === "Escape" && props.onClose) props.onClose();
      }
      document.addEventListener("keydown", onKey);
      return function () {
        document.removeEventListener("keydown", onKey);
        if (back.current && back.current.focus) back.current.focus({ preventScroll: true });
      };
    }, [open]);
    if (!pres[0]) return null;
    function down(e) {
      if (e.button != null && e.button !== 0) return;
      start.current = { y: e.clientY, t: Date.now() };
      dragging[1](true);
      if (e.currentTarget.setPointerCapture) e.currentTarget.setPointerCapture(e.pointerId);
    }
    function move(e) {
      if (!start.current) return;
      var dy = e.clientY - start.current.y;
      drag[1](dy > 0 ? dy : dy / 6);
    }
    function up(e) {
      if (!start.current) return;
      var dy = e.clientY - start.current.y;
      var v = dy / Math.max(1, Date.now() - start.current.t);
      start.current = null;
      dragging[1](false);
      drag[1](0);
      if ((dy > 4 * CH || v > 0.6) && props.onClose) props.onClose();
    }
    var closable = props.closable !== false;
    return h(
      "div",
      {
        className: cx("tui-sheet", props.inline && "tui-sheet--inline", pres[1] && "tui-sheet--closing", props.className),
        onClick: function (e) {
          if (e.target === e.currentTarget && props.onClose) props.onClose();
        }
      },
      h(
        "div",
        {
          ref: panel,
          role: "dialog",
          "aria-modal": props.inline ? undefined : true,
          "aria-label": typeof props.title === "string" ? props.title : "Sheet",
          tabIndex: -1,
          className: cx("tui-sheet__panel", dragging[0] && "tui-sheet__panel--drag"),
          style: merge(drag[0] ? { transform: "translateY(" + drag[0] + "px)" } : {}, props.style)
        },
        h(
          "div",
          { className: "tui-sheet__grab", onPointerDown: down, onPointerMove: move, onPointerUp: up, onPointerCancel: up },
          h("span", { className: "tui-sheet__handle", "aria-hidden": true }, "━━━━"),
          props.title || closable
            ? h(
                "div",
                { className: "tui-sheet__head" },
                h("span", { className: "tui-sheet__title" }, props.title),
                closable
                  ? h("button", { type: "button", className: "tui-sheet__close", onClick: props.onClose, onPointerDown: function (e) { e.stopPropagation(); }, "aria-label": "Close" }, "×")
                  : null
              )
            : null
        ),
        h("div", { ref: bodyRef, className: "tui-sheet__body" }, props.children),
        props.actions ? h("div", { className: "tui-sheet__actions" }, props.actions) : null
      )
    );
  }

  function ActionSheet(props) {
    var path = useState([]);
    useEffect(function () {
      if (props.open === false) {
        var id = setTimeout(function () { path[1]([]); }, 300);
        return function () { clearTimeout(id); };
      }
      return undefined;
    }, [props.open]);
    var depth = path[0].length;
    var parent = depth ? path[0][depth - 1] : null;
    var items = parent ? parent.submenu : props.items || [];
    function pick(it) {
      if (it.submenu) {
        path[1](path[0].concat([it]));
        return;
      }
      if (it.onSelect) it.onSelect(it);
      if (props.onAction) props.onAction(it);
      if (props.onClose && !it.keepOpen) props.onClose();
    }
    var rows = items.map(function (it, i) {
      if (it.divider) return h("div", { key: "d" + i, className: "tui-actionsheet__divider", role: "separator" });
      return h(Cell, {
        key: it.key || it.label || i,
        role: it.checked != null ? "menuitemcheckbox" : "menuitem",
        icon: it.icon,
        title: it.label,
        description: it.description,
        tone: it.tone,
        disabled: it.disabled,
        checked: it.checked,
        chevron: !!it.submenu,
        className: it.icon ? "tui-cell--tile" : undefined,
        onClick: function () { pick(it); }
      });
    });
    return h(
      Sheet,
      { open: props.open, onClose: props.onClose, title: parent ? parent.label : props.title, inline: props.inline, closable: false, className: cx("tui-actionsheet", props.className) },
      h(
        ScreenStack,
        { screenKey: depth, order: depth, kind: "push" },
        h(
          "div",
          null,
          parent
            ? h(Cell, { key: "back", className: "tui-actionsheet__back", icon: "←", title: path[0].length > 1 ? path[0][depth - 2].label : props.title || "back", chevron: false, onClick: function () { path[1](path[0].slice(0, -1)); } })
            : props.description
              ? h("div", { className: "tui-actionsheet__desc" }, props.description)
              : null,
          h("div", { role: "menu", "aria-label": parent ? parent.label : typeof props.title === "string" ? props.title : "Actions" }, rows)
        )
      ),
      h("button", { type: "button", className: "tui-actionsheet__cancel", onClick: props.onClose }, props.cancelLabel || "Cancel")
    );
  }

  var TOAST_MARKS = { success: "✓", error: "*", warning: "!", info: "•" };

  function Toast(props) {
    var open = props.open !== false;
    var pres = useMobilePresence(open, 220);
    var duration = props.duration == null ? 4000 : props.duration;
    var hold = useState(false);
    var sx = useState(null);
    var flung = useState(0);
    var closeRef = useRef(null);
    closeRef.current = props.onClose;
    var swipe = useHDrag({
      both: true,
      start: function () { hold[1](true); },
      move: function (dx) { sx[1](dx); },
      end: function (dx, v, cancelled) {
        sx[1](null);
        hold[1](false);
        if (cancelled || !(Math.abs(dx) > 6 * CW || Math.abs(v) > 0.5)) return;
        flung[1](dx < 0 ? -1 : 1);
        if (closeRef.current) closeRef.current();
      }
    });
    useEffect(function () {
      if (open) flung[1](0);
    }, [open]);
    useEffect(function () {
      if (!open || !duration || hold[0] || !props.onClose) return undefined;
      var id = setTimeout(props.onClose, duration);
      return function () { clearTimeout(id); };
    }, [open, duration, hold[0], props.message]);
    if (!pres[0]) return null;
    var tone = props.tone;
    var mark = props.mark != null ? props.mark : TOAST_MARKS[tone];
    var a = props.action;
    return h(
      "div",
      {
        role: tone === "error" ? "alert" : "status",
        "aria-live": tone === "error" ? "assertive" : "polite",
        className: cx("tui-toast", props.inline && "tui-toast--inline", pres[1] && "tui-toast--closing", sx[0] != null && "tui-toast--drag", flung[0] && "tui-toast--flung", props.className),
        style: merge(
          { "--tui-toast-rows": props.offset == null ? 4 : props.offset },
          sx[0] != null ? { transform: "translateX(" + sx[0] + "px)", opacity: Math.max(0.2, 1 - Math.abs(sx[0]) / 240) } : flung[0] ? { transform: "translateX(" + flung[0] * 110 + "%)", opacity: 0 } : {},
          props.style
        ),
        onPointerDown: swipe.onPointerDown,
        onPointerMove: swipe.onPointerMove,
        onPointerUp: swipe.onPointerUp,
        onPointerCancel: swipe.onPointerCancel,
        onPointerEnter: function (e) { if (e.pointerType === "mouse") hold[1](true); },
        onPointerLeave: function (e) { if (e.pointerType === "mouse") hold[1](false); },
        onFocus: function () { hold[1](true); },
        onBlur: function () { hold[1](false); }
      },
      mark ? h("span", { className: cx("tui-toast__mark", tone && "tui-toast__mark--" + tone), "aria-hidden": true }, mark) : null,
      h("span", { className: "tui-toast__msg" }, props.message),
      a
        ? h(
            "button",
            {
              type: "button",
              className: "tui-toast__action",
              onClick: function () {
                if (a.onClick) a.onClick();
                if (props.onClose) props.onClose();
              }
            },
            a.label
          )
        : null
    );
  }

  /* ------------------------------------------------------------------
   * Choreography. Three motion scopes, named for the easing tokens:
   * glide (default), snap (moments) and terminal (instant redraw). The
   * catalog classes read the scope's variables, so the same code is calm,
   * lively or raw depending on where it sits.
   * ------------------------------------------------------------------ */

  function MotionScope(props) {
    return h(props.as || "div", { "data-motion": props.kind || "glide", className: props.className, style: props.style }, props.children);
  }

  function staggerIndex(i) {
    return i == null ? undefined : Math.min(i, 12);
  }

  function Motion(props) {
    var style = merge(props.index != null ? { "--tui-m-i": staggerIndex(props.index) } : {}, props.cols ? { "--tui-m-cols": props.cols } : {});
    return h(
      props.as || "div",
      {
        key: props.replay == null ? "m" : "m" + String(props.replay),
        className: cx("tui-m", "tui-m-" + (props.name || "print"), props.className),
        style: merge(style, props.style)
      },
      props.children
    );
  }

  // Keeps its child mounted until the exit animation (and, with collapse, the height) has finished.
  function Presence(props) {
    var show = !!props.show;
    var st = useState(show ? "in" : "gone");
    var phase = st[0];
    var ref = useRef(null);
    var firstIndex = useRef(show ? props.index : null);
    var appear = useRef(props.appear !== false || !show);
    useEffect(function () {
      if (!show) appear.current = true;
      if (show) {
        if (phase !== "in") st[1]("in");
        var el = ref.current;
        if (el) {
          el.style.height = "";
          el.style.overflow = "";
          el.style.transition = "";
          el.style.marginTop = "";
          el.style.marginBottom = "";
        }
      } else if (phase === "in") st[1]("out");
    }, [show]);
    useEffect(function () {
      if (phase !== "out") return undefined;
      var el = ref.current;
      var done = false;
      var collapsing = false;
      var timers = [];
      function finish() {
        if (done) return;
        done = true;
        firstIndex.current = null;
        st[1]("gone");
        if (props.onExited) props.onExited();
      }
      function collapse() {
        if (collapsing) return;
        collapsing = true;
        if (!props.collapse || !el || reducedMotion()) return finish();
        el.style.height = el.offsetHeight + "px";
        el.style.overflow = "hidden";
        el.getBoundingClientRect();
        el.style.transition = "height var(--tui-m-in) var(--tui-m-ease-move), margin var(--tui-m-in) var(--tui-m-ease-move)";
        el.style.height = "0px";
        el.style.marginTop = "0px";
        el.style.marginBottom = "0px";
        el.addEventListener("transitionend", function (e) {
          if (e.target === el && e.propertyName === "height") finish();
        });
        timers.push(setTimeout(finish, 700));
      }
      function onEnd(e) {
        if (e.target === el) collapse();
      }
      if (!el) {
        finish();
        return undefined;
      }
      el.addEventListener("animationend", onEnd);
      timers.push(setTimeout(collapse, 600));
      return function () {
        done = true;
        el.removeEventListener("animationend", onEnd);
        timers.forEach(clearTimeout);
      };
    }, [phase]);
    if (phase === "gone" && !show) return null;
    var out = phase === "out";
    var name = out ? props.exit || "clear" : props.enter || "print";
    var animate = out || appear.current;
    return h(
      props.as || "div",
      {
        ref: ref,
        className: cx("tui-mwrap", animate && "tui-m", animate && "tui-m-" + name, props.className),
        style: merge(firstIndex.current != null ? { "--tui-m-i": staggerIndex(firstIndex.current) } : {}, props.style),
        "aria-hidden": out ? true : undefined,
        inert: out ? "" : undefined
      },
      props.children
    );
  }

  function Stagger(props) {
    var name = props.name || "print";
    var mounted = useRef(false);
    useEffect(function () {
      var id = setTimeout(function () { mounted.current = true; }, 0);
      return function () { clearTimeout(id); };
    }, []);
    var i = 0;
    var kids = React.Children.map(props.children, function (c) {
      if (c == null || c === false) return c;
      var idx = mounted.current ? 0 : staggerIndex(i++);
      return h(
        props.itemAs || "div",
        { key: c.key != null ? c.key : "s" + idx + "-" + i, className: cx("tui-mwrap", "tui-m", "tui-m-" + name, props.itemClassName), style: { "--tui-m-i": idx } },
        c
      );
    });
    return h(props.as || "div", { className: props.className, style: props.style }, kids);
  }

  // Remembers the last child under a key; when the key changes, the old one leaves while the new one arrives.
  function useHandover(key, node) {
    var cur = useRef({ key: key, node: node, n: 0 });
    var outs = useState([]);
    if (cur.current.key !== key) {
      var gone = cur.current;
      cur.current = { key: key, node: node, n: gone.n + 1 };
      outs[1](function (o) { return o.concat([gone]).slice(-2); });
    } else {
      cur.current.node = node;
    }
    function drop(n) {
      outs[1](function (o) { return o.filter(function (x) { return x.n !== n; }); });
    }
    return { cur: cur.current, outs: outs[0], drop: drop };
  }

  function Swap(props) {
    var s = useHandover(props.swapKey, props.children);
    return h(
      props.as || "span",
      { className: cx("tui-swap", props.className), "aria-live": props["aria-live"], style: props.style },
      s.outs.map(function (o) {
        return h(
          "span",
          {
            key: "o" + o.n,
            className: "tui-swap__item tui-m tui-m-" + (props.exit || "roll-out"),
            "aria-hidden": true,
            onAnimationEnd: function (e) { if (e.target === e.currentTarget) s.drop(o.n); }
          },
          o.node
        );
      }),
      h("span", { key: "c" + s.cur.n, className: cx("tui-swap__item", s.cur.n > 0 && "tui-m tui-m-" + (props.enter || "roll-in")) }, s.cur.node)
    );
  }

  function ScreenStack(props) {
    var order = props.order == null ? 0 : props.order;
    var s = useHandover(props.screenKey, props.children);
    var t = useRef({ n: 0, order: order, dir: 0, kind: props.kind || "push" });
    if (s.cur.n !== t.current.n) {
      var was = t.current.order;
      t.current = { n: s.cur.n, order: order, dir: order > was ? 1 : order < was ? -1 : 0, kind: props.kind || "push" };
    } else t.current.order = order;
    var tr = t.current;
    var ref = useRef(null);
    function name(out) {
      if (!tr.dir) return out ? "fade-out" : "fade-in";
      return (tr.kind === "tab" ? "tab" : "push") + (out ? "-out-" : "-in-") + (tr.dir > 0 ? "fwd" : "back");
    }
    useEffect(function () {
      if (!tr.n || !ref.current || tr.kind !== "push") return;
      var body = ref.current.closest(".tui-mobile__body");
      if (body) body.scrollTop = 0;
    }, [props.screenKey]);
    return h(
      "div",
      { ref: ref, className: cx("tui-stack", props.className), style: props.style },
      s.outs.map(function (o) {
        return h(
          "div",
          {
            key: "o" + o.n,
            className: "tui-stack__screen tui-stack__screen--out tui-m tui-m-" + name(true),
            "aria-hidden": true,
            inert: "",
            onAnimationEnd: function (e) { if (e.target === e.currentTarget) s.drop(o.n); }
          },
          o.node
        );
      }),
      h("div", { key: "c" + s.cur.n, className: cx("tui-stack__screen", s.cur.n > 0 && "tui-m tui-m-" + name(false)) }, s.cur.node)
    );
  }

  /* ---------- Loading and empty states ---------- */

  var SKEL_TITLE = [14, 10, 17, 12, 15];
  var SKEL_DESC = [24, 19, 27, 21, 16];

  function skelBar(n, cls) {
    var s = repeat("░", Math.max(1, n));
    return h("span", { className: cx("tui-skel__bar", cls), "data-fill": s }, s);
  }

  function Skeleton(props) {
    var variant = props.variant || "text";
    var c = props.cols || 24;
    var body;
    if (variant === "cell") {
      var n = props.count || 3;
      var two = props.description !== false;
      body = [];
      for (var i = 0; i < n; i++) {
        body.push(
          h(
            "div",
            { key: i, className: cx("tui-skel-cell", two && "tui-skel-cell--two") },
            props.icon ? skelBar(1, "tui-skel-cell__icon") : null,
            h(
              "span",
              { className: "tui-skel-cell__text" },
              skelBar(SKEL_TITLE[i % 5]),
              two ? skelBar(SKEL_DESC[i % 5]) : null
            ),
            props.value !== false ? skelBar(5, "tui-skel-cell__value") : null
          )
        );
      }
    } else if (variant === "block") {
      var r = props.rows || 3;
      body = [];
      for (var j = 0; j < r; j++) body.push(h("span", { key: j, className: "tui-skel__line" }, skelBar(c)));
    } else {
      var lines = props.lines || 1;
      body = [];
      for (var k = 0; k < lines; k++) {
        var w = k === lines - 1 && lines > 1 ? Math.max(1, Math.round(c * 0.6)) : c;
        body.push(h("span", { key: k, className: "tui-skel__line" }, skelBar(w)));
      }
    }
    return h(
      "div",
      { className: cx("tui-skel", "tui-skel--" + variant, props.still && "tui-skel--still", props.className), style: props.style },
      props.label ? h("span", { className: "tui-sr" }, props.label) : null,
      h("div", { "aria-hidden": true }, body)
    );
  }

  function EmptyState(props) {
    var mark =
      props.mark === undefined
        ? h(
            Box,
            { variant: "rounded", cols: 12, rows: 3, padX: 1 },
            h("span", { className: "tui-t-highlight" }, "> "),
            h("span", { className: cx("tui-cursor", !reducedMotion() && "tui-cursor--blink") })
          )
        : props.mark;
    var i = 0;
    function part(cls, node) {
      return h("div", { className: cx("tui-m tui-m-" + (props.motion || "print"), cls), style: { "--tui-m-i": i++ } }, node);
    }
    return h(
      "div",
      { className: cx("tui-empty", props.className), style: props.style, role: props.role },
      mark ? part("tui-empty__mark", mark) : null,
      part("tui-empty__title", props.title),
      props.description ? part("tui-empty__desc", props.description) : null,
      props.action ? part("tui-empty__action", props.action) : null
    );
  }

  /* ------------------------------------------------------------------
   * Touch. Inside a MobileScreen, a press shows after a short beat, so a
   * scroll never lights up the rows it passes; a quick tap still shows
   * briefly; moving more than ten pixels cancels it. Pressable parts get
   * data-pressed, which the styles use instead of :active.
   * ------------------------------------------------------------------ */

  var PRESSABLE = "button, a[href], [role=button], [role=switch], [role=radio], [role=menuitem], [role=tab], .tui-pressable";
  var pressInstalled = false;

  function installPress() {
    if (pressInstalled || typeof document === "undefined") return;
    pressInstalled = true;
    var el = null;
    var timer = 0;
    var sx = 0;
    var sy = 0;
    var mouse = false;
    function clear() {
      clearTimeout(timer);
      if (el) el.removeAttribute("data-pressed");
      el = null;
    }
    document.addEventListener(
      "pointerdown",
      function (e) {
        clear();
        var t = e.target && e.target.closest ? e.target.closest(PRESSABLE) : null;
        if (!t || !t.closest(".tui-mobile") || t.disabled || t.getAttribute("aria-disabled") === "true") return;
        el = t;
        sx = e.clientX;
        sy = e.clientY;
        mouse = e.pointerType === "mouse";
        if (mouse) t.setAttribute("data-pressed", "");
        else timer = setTimeout(function () { if (el === t) t.setAttribute("data-pressed", ""); }, 90);
      },
      true
    );
    document.addEventListener(
      "pointermove",
      function (e) {
        if (el && (Math.abs(e.clientX - sx) > 10 || Math.abs(e.clientY - sy) > 10)) clear();
      },
      true
    );
    document.addEventListener(
      "pointerup",
      function () {
        if (!el) return;
        var t = el;
        clearTimeout(timer);
        el = null;
        if (mouse) {
          t.removeAttribute("data-pressed");
          return;
        }
        t.setAttribute("data-pressed", "");
        setTimeout(function () { t.removeAttribute("data-pressed"); }, 120);
      },
      true
    );
    document.addEventListener("pointercancel", clear, true);
    window.addEventListener("scroll", clear, true);
  }
  installPress();

  // Horizontal drags that leave vertical scrolling to the browser. Returns pointer handlers.
  function useHDrag(opts) {
    var d = useRef(null);
    var o = useRef(opts);
    o.current = opts;
    function down(e) {
      if (e.pointerType === "mouse" && e.button !== 0) return;
      if (o.current.accept && !o.current.accept(e)) return;
      d.current = { x0: e.clientX, y0: e.clientY, t: Date.now(), on: false, id: e.pointerId, el: e.currentTarget };
    }
    function move(e) {
      var s = d.current;
      if (!s || e.pointerId !== s.id) return;
      var dx = e.clientX - s.x0;
      var dy = e.clientY - s.y0;
      if (!s.on) {
        if (Math.abs(dx) < 8 && Math.abs(dy) < 8) return;
        if (Math.abs(dy) > Math.abs(dx) || (o.current.dir && dx * o.current.dir < 0 && !o.current.both)) {
          d.current = null;
          return;
        }
        s.on = true;
        try { s.el.setPointerCapture(e.pointerId); } catch (err) { /* not capturable */ }
        if (o.current.start) o.current.start();
      }
      o.current.move(dx);
    }
    function up(e) {
      var s = d.current;
      d.current = null;
      if (!s || !s.on) return;
      var dx = e.clientX - s.x0;
      var v = dx / Math.max(1, Date.now() - s.t);
      o.current.end(dx, v, e.type === "pointercancel");
    }
    return { onPointerDown: down, onPointerMove: move, onPointerUp: up, onPointerCancel: up };
  }

  // Vertical pulls that must hold the scroll still (pull to refresh, a sheet dragged by its content).
  // Touch events, because pointer events are cancelled as soon as the browser starts scrolling.
  function usePullDown(ref, enabled, opts) {
    var o = useRef(opts);
    o.current = opts;
    useEffect(function () {
      var el = ref.current;
      if (!el || !enabled) return undefined;
      var y0 = null;
      var t0 = 0;
      var on = false;
      function start(e) {
        on = false;
        y0 = e.touches.length === 1 && el.scrollTop <= 0 && (!o.current.ready || o.current.ready()) ? e.touches[0].clientY : null;
        t0 = Date.now();
      }
      function move(e) {
        if (y0 == null) return;
        var dy = e.touches[0].clientY - y0;
        if (!on && (dy <= 0 || el.scrollTop > 0)) {
          y0 = null;
          return;
        }
        on = true;
        if (e.cancelable) e.preventDefault();
        o.current.move(Math.max(0, dy));
      }
      function end(e) {
        if (!on) {
          y0 = null;
          return;
        }
        var t = e.changedTouches && e.changedTouches[0];
        var dy = t ? t.clientY - y0 : 0;
        y0 = null;
        on = false;
        o.current.end(Math.max(0, dy), dy / Math.max(1, Date.now() - t0), e.type === "touchcancel");
      }
      el.addEventListener("touchstart", start, { passive: true });
      el.addEventListener("touchmove", move, { passive: false });
      el.addEventListener("touchend", end);
      el.addEventListener("touchcancel", end);
      return function () {
        el.removeEventListener("touchstart", start);
        el.removeEventListener("touchmove", move);
        el.removeEventListener("touchend", end);
        el.removeEventListener("touchcancel", end);
      };
    }, [enabled]);
  }

  // A Cell with actions behind it: swipe left to reveal, tap one, swipe right or tap the row to close.
  function SwipeCell(props) {
    var acts = props.actions;
    var widths = acts.map(function (a) { return (String(a.label).length + 4) * CW; });
    var total = widths.reduce(function (s, w) { return s + w; }, 0);
    var open = useState(false);
    var drag = useState(null);
    var box = useRef(null);
    var swallow = useRef(false);
    var base = open[0] ? -total : 0;
    var hd = useHDrag({
      both: true,
      move: function (dx) {
        var x = base + dx;
        if (x > 0) x = x / 4;
        if (x < -total) x = -total + (x + total) / 4;
        drag[1](x);
      },
      end: function (dx, v, cancelled) {
        swallow.current = true;
        setTimeout(function () { swallow.current = false; }, 60);
        drag[1](null);
        if (cancelled) return;
        var x = base + dx;
        open[1](v < -0.4 ? true : v > 0.4 ? false : x < -total / 2);
      }
    });
    useEffect(function () {
      if (!open[0]) return undefined;
      function away(e) {
        if (box.current && !box.current.contains(e.target)) open[1](false);
      }
      document.addEventListener("pointerdown", away, true);
      return function () { document.removeEventListener("pointerdown", away, true); };
    }, [open[0]]);
    var x = drag[0] == null ? base : drag[0];
    var cellProps = merge(props, {
      actions: null,
      className: cx(props.className, "tui-swipe__row"),
      style: merge(props.style, { transform: x ? "translateX(" + x + "px)" : undefined })
    });
    return h(
      "div",
      {
        ref: box,
        className: cx("tui-swipe", drag[0] != null && "tui-swipe--drag", open[0] && "tui-swipe--open"),
        onClickCapture: function (e) {
          var inActions = e.target.closest && e.target.closest(".tui-swipe__actions");
          if (swallow.current || (open[0] && !inActions)) {
            e.preventDefault();
            e.stopPropagation();
            if (!swallow.current) open[1](false);
          }
        },
        onPointerDown: hd.onPointerDown,
        onPointerMove: hd.onPointerMove,
        onPointerUp: hd.onPointerUp,
        onPointerCancel: hd.onPointerCancel
      },
      h(
        "div",
        { className: "tui-swipe__actions", style: { width: total + "px" } },
        acts.map(function (a, i) {
          return h(
            "button",
            {
              key: a.key || i,
              type: "button",
              className: cx("tui-swipe__action", a.tone && "tui-swipe__action--" + a.tone),
              style: { width: widths[i] + "px" },
              onFocus: function () { open[1](true); },
              onClick: function () {
                open[1](false);
                if (a.onSelect) a.onSelect(a);
              }
            },
            a.label
          );
        })
      ),
      h(Cell, cellProps)
    );
  }

  /* ------------------------------------------------------------------
   * Chooser. A list you scroll, drag or step through to choose; moving
   * the cursor is the choice. Three depths: 'fisheye' (rows shrink with
   * distance from the cursor, all of them stay visible), 'drum' (the
   * cursor stays in the middle, rows bulge like the Picker) and 'flat'.
   * Reduced motion always gets 'flat'.
   * ------------------------------------------------------------------ */

  var CHOOSER_K = { subtle: 0.6, medium: 1, strong: 1.5 };

  // Fisheye: a row d rows from the cursor keeps s of its width and sy of its height, and the
  // rows close up, so the further ones take less room and more of the list fits.
  function chooserFisheye(d, k) {
    var c = Math.cos(clamp(d * 0.22 * k, -1.2, 1.2));
    var s = 0.45 + 0.55 * c;
    return { s: s, sy: s * (0.6 + 0.4 * c) };
  }
  // Height in rows taken by the stretch of list from a to b when the cursor is at pos.
  function chooserSpan(a, b, pos, k) {
    var sign = b < a ? -1 : 1, lo = Math.min(a, b), hi = Math.max(a, b), sum = 0, step = 0.25;
    for (var t = lo; t < hi; t += step) sum += chooserFisheye(Math.min(t + step / 2, hi) - pos, k).sy * Math.min(step, hi - t);
    return sign * sum;
  }

  function chooserDrum(d, k, row) {
    var b = 0.38 * k;
    var a = clamp(d * b, -1.4, 1.4);
    var c = Math.cos(a);
    var s = 0.3 + 0.7 * c;
    var y = (row / b) * Math.sin(a) - d * row;
    return { transform: "translateY(" + y.toFixed(1) + "px) scale(" + s.toFixed(3) + "," + (s * c).toFixed(3) + ")", opacity: String(clamp((2.6 - Math.abs(d)) / 0.5, 0, 1)) };
  }

  function Chooser(props) {
    var items = (props.items || []).map(function (it) { return typeof it === "string" || typeof it === "number" ? { label: String(it), value: it } : it; });
    var n = items.length;
    var still = reducedMotion();
    var depth = still ? "flat" : props.depth || "fisheye";
    var k = CHOOSER_K[props.strength] || (typeof props.strength === "number" ? props.strength : 1);
    var touch = useState(false);
    var row = touch[0] ? PICK : CH;
    var shown = props.rows || (depth === "drum" ? 5 : touch[0] ? 7 : 9);
    var start = Math.max(0, items.findIndex(function (it) { return it.value === (props.value !== undefined ? props.value : props.defaultValue); }));
    var cur = useState(start);
    var c = props.value !== undefined ? Math.max(0, items.findIndex(function (it) { return it.value === props.value; })) : cur[0];
    var ref = useRef(null);
    var bar = useRef(null);
    var rowEls = useRef([]);
    var a = useRef({ pos: c, off: null, offT: 0, c: c, drag: null, raf: 0, wheel: 0, row: row }).current;
    var idBase = useRef("tui-ch-" + Math.random().toString(36).slice(2, 8)).current;

    function targetOff(i) {
      if (depth === "drum") return i - (shown - 1) / 2;
      var o = a.offT;
      if (i < o + 1) o = i - 1;
      if (i > o + shown - 2) o = i - shown + 2;
      return clamp(o, 0, Math.max(0, n - shown));
    }
    function paint() {
      if (depth === "fisheye") {
        var view = shown * row;
        var above = chooserSpan(0, a.pos, a.pos, k) * row;
        var below = chooserSpan(a.pos, n, a.pos, k) * row;
        var top = Math.min(above, Math.max(view / 2 - row / 2, view - below));
        for (var j = 0; j < n; j++) {
          var r = rowEls.current[j];
          if (!r) continue;
          var f = chooserFisheye(j - a.pos, k);
          var y = top + chooserSpan(a.pos, j, a.pos, k) * row;
          r.style.top = "0px";
          r.style.transform = y > view + row || y < -2 * row ? "translateY(" + y.toFixed(1) + "px) scale(0)" : "translateY(" + y.toFixed(1) + "px) scale(" + f.s.toFixed(3) + "," + f.sy.toFixed(3) + ")";
          r.style.opacity = "";
        }
        if (bar.current) bar.current.style.transform = "translateY(" + top.toFixed(2) + "px)";
        return;
      }
      for (var i = 0; i < n; i++) {
        var el = rowEls.current[i];
        if (!el) continue;
        var t = depth === "drum" ? chooserDrum(i - a.pos, k, row) : { transform: "", opacity: "" };
        el.style.top = (i - a.off) * row + "px";
        el.style.transform = t.transform;
        el.style.opacity = t.opacity;
      }
      if (bar.current) bar.current.style.transform = "translateY(" + ((a.pos - a.off) * row).toFixed(2) + "px)";
    }
    function tick() {
      a.raf = 0;
      var tp = a.drag ? a.pos : a.c;
      var f = still ? 1 : 0.22;
      a.pos += (tp - a.pos) * f;
      a.off += (a.offT - a.off) * f;
      if (Math.abs(tp - a.pos) < 0.002) a.pos = tp;
      if (Math.abs(a.offT - a.off) < 0.002) a.off = a.offT;
      paint();
      if (a.pos !== tp || a.off !== a.offT) a.raf = requestAnimationFrame(tick);
    }
    function kick() {
      if (!a.raf) a.raf = requestAnimationFrame(tick);
    }
    function go(i) {
      i = clamp(i, 0, n - 1);
      var dir = i >= a.c ? 1 : -1;
      while (i >= 0 && i < n && items[i].disabled) i += dir;
      if (i < 0 || i >= n) return;
      var changed = i !== a.c;
      a.c = i;
      a.offT = targetOff(i);
      if (props.value === undefined) cur[1](i);
      if (changed && props.onChange) props.onChange(items[i].value, i);
      kick();
    }

    useLayoutEffect(function () {
      var t = !!(ref.current && ref.current.closest && ref.current.closest(".tui-mobile"));
      if (t !== touch[0]) touch[1](t);
    }, []);
    useLayoutEffect(function () {
      a.c = c;
      a.offT = targetOff(c);
      if (a.off == null || a.row !== row) {
        a.off = a.offT;
        a.pos = c;
        a.row = row;
      }
      paint();
      kick();
    });
    useEffect(function () {
      var el = ref.current;
      function onWheel(e) {
        e.preventDefault();
        a.wheel += e.deltaY;
        var step = row === CH ? 30 : 50;
        while (Math.abs(a.wheel) >= step) {
          var s = a.wheel > 0 ? 1 : -1;
          a.wheel -= s * step;
          go(a.c + s);
        }
      }
      el.addEventListener("wheel", onWheel, { passive: false });
      return function () {
        el.removeEventListener("wheel", onWheel);
        cancelAnimationFrame(a.raf);
        a.raf = 0;
      };
    }, [row, depth]);

    function onKey(e) {
      var step = { ArrowUp: -1, k: -1, ArrowDown: 1, j: 1, PageUp: -5, PageDown: 5 }[e.key];
      if (step) go(a.c + step);
      else if (e.key === "Home") go(0);
      else if (e.key === "End") go(n - 1);
      else if ((e.key === "Enter" || e.key === " ") && props.onActivate) props.onActivate(items[a.c].value, a.c);
      else return;
      e.preventDefault();
    }
    function down(e) {
      if (e.button) return;
      a.drag = { y: e.clientY, pos: a.pos, moved: false };
      ref.current.setPointerCapture(e.pointerId);
    }
    function move(e) {
      var d = a.drag;
      if (!d) return;
      var dy = e.clientY - d.y;
      if (Math.abs(dy) > 4) d.moved = true;
      if (!d.moved) return;
      a.pos = clamp(d.pos - dy / row, 0, n - 1);
      if (depth === "drum") a.off = a.offT = a.pos - (shown - 1) / 2;
      var i = Math.round(a.pos);
      if (i !== a.c && !(items[i] && items[i].disabled)) {
        a.c = i;
        if (depth !== "drum") a.offT = targetOff(i);
        if (props.value === undefined) cur[1](i);
        if (props.onChange) props.onChange(items[i].value, i);
      }
      paint();
      kick();
    }
    function up(e) {
      var d = a.drag;
      a.drag = null;
      if (!d) return;
      if (d.moved) {
        go(Math.round(a.pos));
        return;
      }
      var r = ref.current.getBoundingClientRect();
      var y = (e.clientY - r.top) / row + a.off;
      var hit = -1;
      // A tap lands on the row drawn under the finger, transforms included.
      for (var i = 0; i < n; i++) {
        var el = rowEls.current[i];
        if (!el) continue;
        var b = el.getBoundingClientRect();
        if (e.clientY >= b.top && e.clientY < b.bottom && b.height > 0) { hit = i; break; }
      }
      if (hit < 0) hit = Math.floor(y);
      if (hit === a.c && props.onActivate) props.onActivate(items[hit].value, hit);
      else go(hit);
    }

    return h(
      "div",
      {
        ref: ref,
        className: cx("tui-chooser", "tui-chooser--" + depth, props.className),
        tabIndex: 0,
        role: "listbox",
        "aria-label": props.label,
        "aria-activedescendant": n ? idBase + "-" + c : undefined,
        style: merge({ height: shown * row + "px", width: props.cols ? cols(props.cols) : undefined, "--tui-chooser-row": row + "px" }, props.style),
        onKeyDown: onKey,
        onPointerDown: down,
        onPointerMove: move,
        onPointerUp: up,
        onPointerCancel: up
      },
      h("span", { ref: bar, className: "tui-chooser__bar", "aria-hidden": true }),
      items.map(function (it, i) {
        return h(
          "div",
          {
            key: it.key || (it.value != null ? String(it.value) : i),
            id: idBase + "-" + i,
            role: "option",
            "aria-selected": i === c,
            "aria-disabled": it.disabled || undefined,
            className: cx("tui-chooser__row", i === c && "tui-chooser__row--current", it.disabled && "tui-chooser__row--disabled"),
            ref: function (el) { rowEls.current[i] = el; }
          },
          h("span", { className: "tui-chooser__mark", "aria-hidden": true }, i === c ? "> " : "  "),
          it.label,
          it.hint != null ? h("span", { className: "tui-chooser__hint" }, "  " + it.hint) : null
        );
      })
    );
  }

  /* ------------------------------------------------------------------
   * Pickers. A wheel of rows that scrolls and snaps under the finger,
   * one or more columns side by side, and a portal so a small control
   * can open a Sheet over its whole MobileScreen.
   * ------------------------------------------------------------------ */

  // Renders its children into the MobileScreen around a control (a Sheet opened by a ComboBox covers the screen).
  function MobilePortal(props) {
    var RD = window.ReactDOM;
    if (!props.target) return null;
    return RD && RD.createPortal ? RD.createPortal(props.children, props.target) : props.children;
  }

  function mobileRoot(el) {
    return el && el.closest ? el.closest(".tui-mobile") : null;
  }

  var PICK = 3 * CH;

  // CRT fisheye: rows sit on a drum behind the glass. A row d rows from the band turns
  // d * 22deg away: it slides a little toward the band, shrinks, flattens, and past two
  // rows fades out over the edge.
  var BULGE = 0.38;
  function bulge(d) {
    var a = clamp(d * BULGE, -1.4, 1.4);
    var c = Math.cos(a);
    var s = 0.3 + 0.7 * c;
    var y = (PICK / BULGE) * Math.sin(a) - d * PICK;
    var fade = clamp((2.6 - Math.abs(d)) / 0.5, 0, 1);
    return { transform: "translateY(" + y.toFixed(1) + "px) scale(" + s.toFixed(3) + "," + (s * c).toFixed(3) + ")", opacity: fade.toFixed(2) };
  }

  function PickerColumn(props) {
    var opts = props.options || [];
    var idx = Math.max(0, opts.findIndex(function (o) { return o.value === props.value; }));
    var ref = useRef(null);
    var settle = useRef(0);
    var sent = useRef(idx);
    function paint() {
      var el = ref.current;
      if (!el) return;
      var pos = el.scrollTop / PICK;
      var kids = el.children;
      for (var i = 0; i < kids.length; i++) {
        var d = i - pos;
        var ad = Math.abs(d);
        kids[i].setAttribute("data-d", ad < 0.5 ? "0" : ad < 1.5 ? "1" : "2");
        var b = bulge(d);
        kids[i].style.transform = b.transform;
        kids[i].style.opacity = b.opacity;
      }
    }
    useLayoutEffect(function () {
      var el = ref.current;
      if (!el) return;
      if (idx !== sent.current || Math.round(el.scrollTop / PICK) !== idx) el.scrollTop = idx * PICK;
      sent.current = idx;
      paint();
    }, [idx, opts.length]);
    useEffect(function () {
      return function () { clearTimeout(settle.current); };
    }, []);
    function onScroll() {
      paint();
      clearTimeout(settle.current);
      settle.current = setTimeout(function () {
        var el = ref.current;
        if (!el) return;
        var i = clamp(Math.round(el.scrollTop / PICK), 0, opts.length - 1);
        if (i !== sent.current) {
          sent.current = i;
          if (props.onChange) props.onChange(opts[i].value, i);
        }
      }, 110);
    }
    function go(i) {
      var el = ref.current;
      if (!el || !opts.length) return;
      i = clamp(i, 0, opts.length - 1);
      el.scrollTo({ top: i * PICK, behavior: reducedMotion() ? "auto" : "smooth" });
    }
    function onKey(e) {
      var cur = Math.round(ref.current.scrollTop / PICK);
      var step = { ArrowUp: -1, k: -1, ArrowDown: 1, j: 1, PageUp: -5, PageDown: 5 }[e.key];
      if (step) go(cur + step);
      else if (e.key === "Home") go(0);
      else if (e.key === "End") go(opts.length - 1);
      else return;
      e.preventDefault();
    }
    return h(
      "div",
      {
        ref: ref,
        className: cx("tui-picker__col", props.align && "tui-picker__col--" + props.align),
        role: "listbox",
        tabIndex: 0,
        "aria-label": props.label,
        "aria-activedescendant": undefined,
        onScroll: onScroll,
        onKeyDown: onKey,
        style: props.width ? { flex: "0 0 " + cols(props.width) } : undefined
      },
      opts.map(function (o, i) {
        return h(
          "div",
          {
            key: o.value != null ? String(o.value) : i,
            role: "option",
            "aria-selected": i === idx,
            className: "tui-picker__item",
            "data-d": Math.abs(i - idx) === 0 ? "0" : Math.abs(i - idx) === 1 ? "1" : "2",
            onClick: function () { go(i); }
          },
          o.label
        );
      })
    );
  }

  function Picker(props) {
    var columns = props.columns || [{ options: props.options, value: props.value, label: props.label }];
    var rowsShown = props.rows || 5;
    return h(
      "div",
      {
        className: cx("tui-picker", props.className),
        role: "group",
        "aria-label": props.label,
        style: merge({ "--tui-picker-rows": rowsShown }, props.style)
      },
      h("span", { className: "tui-picker__band", "aria-hidden": true }),
      columns.map(function (c, i) {
        return h(PickerColumn, {
          key: c.key || i,
          options: c.options,
          value: c.value,
          label: c.label,
          align: c.align,
          width: c.cols,
          onChange: function (v, at) {
            if (c.onChange) c.onChange(v, at);
            if (props.onChange) props.columns ? props.onChange(i, v, at) : props.onChange(v, at);
          }
        });
      })
    );
  }


  /* ------------------------------------------------------------------
   * Icons. Nerd Font glyphs, refitted to one cell (TUI Symbols). A glyph
   * is a character like any other: it sits on the grid and takes a tone.
   * ------------------------------------------------------------------ */
  var ICONS = {"branch": 0xF418, "commit": 0xF417, "merge": 0xF419, "pull-request": 0xF407, "compare": 0xF47F, "diff": 0xF4D2, "tag": 0xF412, "repo": 0xF401, "stash": 0xF51E, "history": 0xF464, "git": 0xE702, "file": 0xF4A5, "file-code": 0xF40D, "file-media": 0xF40F, "file-zip": 0xF410, "folder": 0xE5FF, "folder-open": 0xE5FE, "lang-js": 0xE60C, "lang-ts": 0xE628, "lang-py": 0xE606, "lang-go": 0xE627, "lang-rs": 0xE68B, "lang-html": 0xE60E, "lang-css": 0xE614, "lang-md": 0xE609, "lang-json": 0xE60B, "lang-sh": 0xE691, "lang-react": 0xE625, "config": 0xE615, "image": 0xE60D, "lock": 0xF456, "key": 0xF43D, "search": 0xF422, "filter": 0xF4D7, "gear": 0xF423, "plus": 0xF44D, "minus": 0xF48B, "pencil": 0xF448, "trash": 0xF48E, "copy": 0xF4BB, "download": 0xF409, "upload": 0xF40A, "sync": 0xF46A, "link": 0xF44C, "eye": 0xF441, "play": 0xF500, "stop": 0xF46E, "skip": 0xF517, "reply": 0xF4A8, "send": 0xF4FA, "more": 0xF4EB, "command": 0xF4B5, "sidebar": 0xF515, "chevron": 0xF460, "arrow-up": 0xF431, "arrow-down": 0xF433, "check": 0xF42E, "x": 0xF467, "alert": 0xF421, "info": 0xF449, "bell": 0xF49A, "clock": 0xF43A, "dot": 0xF444, "circle": 0xF4AA, "star": 0xF41E, "zap": 0x26A1, "bug": 0xF46F, "shield": 0xF49C, "terminal": 0xF489, "code": 0xF44F, "home": 0xF46D, "person": 0xF415, "comment": 0xF41F, "mail": 0xF42F, "hash": 0xF4DF, "smiley": 0xF4A2, "mobile": 0xF42C, "globe": 0xF484, "cloud": 0xF4AC, "database": 0xF472, "server": 0xF473, "package": 0xF487, "container": 0xF4B7, "rocket": 0xF427, "cpu": 0xF4BC, "graph": 0xF437, "pulse": 0xF469, "log": 0xF4ED, "workflow": 0xF52E, "pl-right": 0xE0B0, "pl-right-thin": 0xE0B1, "pl-left": 0xE0B2, "pl-left-thin": 0xE0B3, "pl-branch": 0xE0A0};

  function iconChar(name) {
    if (name == null) return "";
    if (typeof name === "number") return String.fromCodePoint(name);
    if (ICONS[name] != null) return String.fromCodePoint(ICONS[name]);
    return String(name);
  }

  var FILE_ICONS = {
    js: ["lang-js", "warning"], mjs: ["lang-js", "warning"], cjs: ["lang-js", "warning"], jsx: ["lang-react", "info"],
    ts: ["lang-ts", "info"], tsx: ["lang-react", "info"], py: ["lang-py", "info"], go: ["lang-go", "info"],
    rs: ["lang-rs", "error"], html: ["lang-html", "error"], css: ["lang-css", "accent"], md: ["lang-md", "fg"],
    json: ["lang-json", "warning"], sh: ["lang-sh", "success"], bash: ["lang-sh", "success"], zsh: ["lang-sh", "success"],
    toml: ["config", "muted"], yml: ["config", "muted"], yaml: ["config", "muted"], ini: ["config", "muted"], lock: ["lock", "muted"],
    png: ["image", "highlight"], jpg: ["image", "highlight"], jpeg: ["image", "highlight"], gif: ["image", "highlight"], svg: ["image", "highlight"],
    zip: ["file-zip", "muted"], gz: ["file-zip", "muted"], tar: ["file-zip", "muted"]
  };

  // The icon and tone for a file or folder name: ["folder", "accent"].
  function fileIcon(name, isDir, open) {
    if (isDir) return [open ? "folder-open" : "folder", "accent"];
    var base = String(name || "").toLowerCase();
    if (base === ".gitignore" || base === ".gitattributes") return ["git", "error"];
    if (base === "dockerfile") return ["container", "info"];
    var dot = base.lastIndexOf(".");
    var ext = dot === -1 ? "" : base.slice(dot + 1);
    return FILE_ICONS[ext] || ["file", "muted"];
  }

  function Icon(props) {
    var name = props.name;
    var tone = props.tone;
    if (props.file != null) {
      var fi = fileIcon(props.file, props.dir, props.open);
      name = fi[0];
      if (tone == null) tone = fi[1];
    }
    var label = props.label;
    return h(
      "span",
      {
        className: cx("tui-icon", TONES[tone], props.className),
        style: props.color ? merge({ color: colorValue(props.color) }, props.style) : props.style,
        role: label ? "img" : undefined,
        "aria-label": label || undefined,
        "aria-hidden": label ? undefined : true
      },
      iconChar(name)
    );
  }

  /* Kbd: a key as a terminal user types it, on a bg-control run. */
  function Kbd(props) {
    var keys = props.keys != null ? props.keys : props.children;
    var parts = Array.isArray(keys) ? keys : String(keys).split(/\+(?!$)/);
    var out = [];
    parts.forEach(function (k, i) {
      if (i) out.push(h("span", { key: "p" + i, className: "tui-kbd__plus", "aria-hidden": true }, "+"));
      out.push(h("kbd", { key: "k" + i, className: "tui-kbd__key" }, String(k).toLowerCase()));
    });
    return h("span", { className: cx("tui-kbd", props.className), style: props.style }, out);
  }

  /* ------------------------------------------------------------------
   * Data. Charts are text: eighth blocks, shade blocks and Braille dots
   * on the 9 x 18 grid. Series take chart-1 … chart-6; a legend always
   * names them, so colour is never the only key.
   * ------------------------------------------------------------------ */
  var EIGHTHS_UP = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
  var EIGHTHS_RIGHT = ["", "▏", "▎", "▍", "▌", "▋", "▊", "▉", "█"];
  var SHADES = [" ", "░", "▒", "▓", "█"];

  function seriesColor(i, c) {
    return colorValue(c || "chart-" + ((i % 6) + 1));
  }

  function extent(vals, lo, hi) {
    var mn = lo, mx = hi;
    vals.forEach(function (v) {
      if (v == null || isNaN(v)) return;
      if (lo == null) mn = mn == null ? v : Math.min(mn, v);
      if (hi == null) mx = mx == null ? v : Math.max(mx, v);
    });
    if (mn == null) mn = 0;
    if (mx == null) mx = 1;
    if (mx === mn) mx = mn + 1;
    return [mn, mx];
  }

  function resample(vals, n) {
    if (!n || vals.length === n) return vals.slice();
    var out = [];
    for (var i = 0; i < n; i++) {
      var a = (i * vals.length) / n, b = ((i + 1) * vals.length) / n;
      var s = 0, c = 0;
      for (var j = Math.floor(a); j < Math.ceil(b) && j < vals.length; j++) { if (vals[j] != null) { s += vals[j]; c++; } }
      out.push(c ? s / c : null);
    }
    return out;
  }

  function fmtNum(v, digits) {
    if (v == null || isNaN(v)) return "";
    var a = Math.abs(v);
    if (digits != null) return v.toFixed(digits);
    if (a >= 1e9) return (v / 1e9).toFixed(a >= 1e10 ? 0 : 1) + "G";
    if (a >= 1e6) return (v / 1e6).toFixed(a >= 1e7 ? 0 : 1) + "M";
    if (a >= 1e4) return (v / 1e3).toFixed(a >= 1e5 ? 0 : 1) + "k";
    if (a >= 100 || v === Math.round(v)) return String(Math.round(v));
    return v.toFixed(a >= 10 ? 1 : 2);
  }

  function summary(label, vals) {
    var clean = vals.filter(function (v) { return v != null && !isNaN(v); });
    if (!clean.length) return label || "no data";
    var e = extent(clean);
    return (label ? label + ": " : "") + clean.length + " values, low " + fmtNum(e[0]) + ", high " + fmtNum(e[1]) + ", last " + fmtNum(clean[clean.length - 1]);
  }

  function Sparkline(props) {
    var vals = props.values || [];
    var n = props.cols || vals.length;
    var pts = resample(vals, n);
    var e = extent(pts, props.min, props.max);
    var s = pts.map(function (v) {
      if (v == null) return " ";
      return EIGHTHS_UP[clamp(Math.round(((v - e[0]) / (e[1] - e[0])) * 7) + 1, 1, 8)];
    }).join("");
    return h(
      "span",
      {
        className: cx("tui-spark", props.reveal !== false && "tui-chart--reveal", props.className),
        role: "img",
        "aria-label": summary(props.label, vals),
        style: merge({ color: seriesColor(0, props.color), width: cols(n) }, props.style)
      },
      h("span", { "aria-hidden": true }, s)
    );
  }

  function barRun(frac, width) {
    var eighths = Math.round(clamp(frac, 0, 1) * width * 8);
    return repeat("█", Math.floor(eighths / 8)) + EIGHTHS_RIGHT[eighths % 8];
  }

  function BarChart(props) {
    var data = props.data || [];
    var width = props.cols || 30;
    var vertical = props.orientation === "vertical";
    var vals = data.map(function (d) { return d.value; });
    var mx = props.max != null ? props.max : Math.max.apply(null, vals.concat([0])) || 1;
    var labelCols = props.labelCols || data.reduce(function (m, d) { return Math.max(m, String(d.label).length); }, 0);
    var aria = (props.label ? props.label + ": " : "") + data.map(function (d) { return d.label + " " + fmtNum(d.value, props.digits) + (props.unit || ""); }).join(", ");
    if (vertical) {
      var height = props.rows || 6;
      var colW = props.barCols || 2;
      var gap = props.gap == null ? 1 : props.gap;
      var lines = [];
      for (var r = height - 1; r >= 0; r--) {
        lines.push(
          h(
            "div",
            { key: r, className: "tui-line" },
            data.map(function (d, i) {
              var level = (d.value / mx) * height * 8 - r * 8;
              var ch = level >= 8 ? "█" : level <= 0 ? " " : EIGHTHS_UP[Math.round(level)];
              return h("span", { key: i, style: { color: seriesColor(d.series || 0, d.color), marginRight: cols(gap) } }, repeat(ch, colW));
            })
          )
        );
      }
      return h(
        "div",
        { className: cx("tui-bars tui-bars--vertical", props.reveal !== false && "tui-chart--reveal-up", props.className), role: "img", "aria-label": aria, style: props.style },
        h("div", { "aria-hidden": true }, lines),
        h(
          "div",
          { className: "tui-line tui-t-muted", "aria-hidden": true },
          data.map(function (d, i) { return h("span", { key: i, style: { display: "inline-block", width: cols(colW), marginRight: cols(gap), overflow: "hidden" } }, String(d.label).slice(0, colW)); })
        )
      );
    }
    return h(
      "div",
      { className: cx("tui-bars", props.reveal !== false && "tui-chart--reveal", props.className), role: "img", "aria-label": aria, style: props.style },
      data.map(function (d, i) {
        return h(
          "div",
          { key: d.key || d.label || i, className: "tui-line tui-bars__row", "aria-hidden": true, style: { "--tui-stagger": i } },
          h("span", { className: "tui-bars__label" }, pad(d.label, labelCols)),
          h("span", null, " "),
          h("span", { className: "tui-bars__bar", style: { color: seriesColor(d.series || 0, d.color), width: cols(width) } }, barRun(d.value / mx, width)),
          props.showValue === false ? null : h("span", { className: "tui-bars__value" }, " " + fmtNum(d.value, props.digits) + (props.unit || ""))
        );
      })
    );
  }

  // Braille plotting: each cell is 2 x 4 dots.
  var BRAILLE_BITS = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

  function brailleCanvas(w, hgt) {
    var cells = [];
    for (var i = 0; i < w * hgt; i++) cells.push(0);
    return {
      w: w,
      h: hgt,
      cells: cells,
      set: function (x, y) {
        if (x < 0 || y < 0 || x >= w * 2 || y >= hgt * 4) return;
        cells[Math.floor(y / 4) * w + Math.floor(x / 2)] |= BRAILLE_BITS[y % 4][x % 2];
      },
      line: function (x0, y0, x1, y1) {
        var dx = Math.abs(x1 - x0), dy = -Math.abs(y1 - y0), sx = x0 < x1 ? 1 : -1, sy = y0 < y1 ? 1 : -1, err = dx + dy;
        for (var guard = 0; guard < 4000; guard++) {
          this.set(x0, y0);
          if (x0 === x1 && y0 === y1) break;
          var e2 = 2 * err;
          if (e2 >= dy) { err += dy; x0 += sx; }
          if (e2 <= dx) { err += dx; y0 += sy; }
        }
      },
      rows: function () {
        var out = [];
        for (var r = 0; r < hgt; r++) {
          var s = "";
          for (var c = 0; c < w; c++) {
            var b = cells[r * w + c];
            s += b ? String.fromCharCode(0x2800 + b) : " ";
          }
          out.push(s);
        }
        return out;
      }
    };
  }

  function LineChart(props) {
    var series = props.series || (props.values ? [{ name: props.label || "value", values: props.values }] : []);
    var w = props.cols || 40;
    var hgt = props.rows || 8;
    var all = [];
    series.forEach(function (s) { all = all.concat(s.values || []); });
    var e = extent(all, props.min, props.max);
    var ticks = [e[1], (e[0] + e[1]) / 2, e[0]].map(function (v) { return fmtNum(v, props.digits); });
    var axisW = props.axis === false ? 0 : ticks.reduce(function (m, t) { return Math.max(m, t.length); }, 0) + 2;
    var layers = series.map(function (s, si) {
      var cv = brailleCanvas(w, hgt);
      var vals = s.values || [];
      var last = null;
      var n = vals.length;
      vals.forEach(function (v, i) {
        if (v == null || isNaN(v)) { last = null; return; }
        var x = n === 1 ? 0 : Math.round((i / (n - 1)) * (w * 2 - 1));
        var y = Math.round((1 - (v - e[0]) / (e[1] - e[0])) * (hgt * 4 - 1));
        if (last) cv.line(last[0], last[1], x, y); else cv.set(x, y);
        last = [x, y];
      });
      if (props.fill && si === 0) {
        for (var x = 0; x < w * 2; x++) {
          var col = -1;
          for (var y = 0; y < hgt * 4; y++) { if (cv.cells[Math.floor(y / 4) * w + Math.floor(x / 2)] & BRAILLE_BITS[y % 4][x % 2]) { col = y; break; } }
          if (col >= 0) for (var yy = col + 2; yy < hgt * 4; yy += 2) if (x % 2 === 0) cv.set(x, yy);
        }
      }
      return { rows: cv.rows(), color: seriesColor(si, s.color), name: s.name };
    });
    var plotRows = [];
    for (var r = 0; r < hgt; r++) {
      var tick = r === 0 ? ticks[0] : r === hgt - 1 ? ticks[2] : r === Math.floor((hgt - 1) / 2) ? ticks[1] : "";
      plotRows.push(
        h(
          "div",
          { key: r, className: "tui-line tui-linechart__row" },
          axisW ? h("span", { className: "tui-linechart__axis" }, pad(tick, axisW - 2, "right") + (tick ? " ┤" : "  ")) : null,
          h(
            "span",
            { className: "tui-linechart__plot", style: { width: cols(w) } },
            layers.map(function (l, li) { return h("span", { key: li, className: "tui-linechart__layer", style: { color: l.color } }, l.rows[r]); })
          )
        )
      );
    }
    var aria = (props.label ? props.label + ". " : "") + series.map(function (s) { return summary(s.name, s.values || []); }).join(". ");
    return h(
      "div",
      { className: cx("tui-linechart", props.reveal !== false && "tui-chart--reveal", props.className), role: "img", "aria-label": aria, style: props.style },
      h(
        "div",
        { "aria-hidden": true },
        plotRows,
        axisW
          ? h("div", { className: "tui-line tui-linechart__axis" }, repeat(" ", axisW - 1) + "└" + repeat("─", w))
          : null,
        props.xLabels
          ? h(
              "div",
              { className: "tui-line tui-linechart__axis" },
              repeat(" ", axisW) +
                (function () {
                  var row = repeat(" ", w).split("");
                  var xl = props.xLabels;
                  xl.forEach(function (t, i) {
                    var at = xl.length === 1 ? 0 : Math.round((i / (xl.length - 1)) * (w - 1));
                    var start = clamp(i === xl.length - 1 ? at - String(t).length + 1 : i === 0 ? at : at - Math.floor(String(t).length / 2), 0, w - String(t).length);
                    for (var k = 0; k < String(t).length; k++) row[start + k] = String(t).charAt(k);
                  });
                  return row.join("");
                })()
            )
          : null,
        series.length > 1 || props.legend
          ? h(
              "div",
              { className: "tui-line tui-chart__legend", style: { paddingLeft: cols(axisW) } },
              layers.map(function (l, i) {
                return h("span", { key: i, className: "tui-chart__key" }, h("span", { style: { color: l.color } }, "━━"), " " + l.name);
              })
            )
          : null
      )
    );
  }

  function Heatmap(props) {
    var data = props.data || [];
    var cw = props.cellCols || 2;
    var flat = [];
    data.forEach(function (r) { flat = flat.concat(r); });
    var e = extent(flat, props.min == null ? 0 : props.min, props.max);
    var levels = SHADES.length - 1;
    var rowLabels = props.rowLabels || [];
    var lw = rowLabels.reduce(function (m, l) { return Math.max(m, String(l).length); }, 0);
    var color = seriesColor(0, props.color);
    function level(v) {
      if (v == null || isNaN(v) || v <= e[0]) return 0;
      return clamp(Math.ceil(((v - e[0]) / (e[1] - e[0])) * levels), 1, levels);
    }
    var lines = data.map(function (row, ri) {
      return h(
        "div",
        { key: ri, className: "tui-line" },
        lw ? h("span", { className: "tui-t-muted" }, pad(rowLabels[ri] || "", lw) + " ") : null,
        row.map(function (v, ci) {
          var l = level(v);
          var title = (rowLabels[ri] ? rowLabels[ri] + " " : "") + (props.colLabels && props.colLabels[ci] ? props.colLabels[ci] + ": " : "") + fmtNum(v) + (props.unit || "");
          return h(
            "span",
            { key: ci, className: "tui-heat__cell", title: title, style: { color: l ? color : "var(--fg-faint)" } },
            l ? repeat(SHADES[l], cw) : repeat(props.empty || "·", 1) + repeat(" ", cw - 1)
          );
        })
      );
    });
    var colLabels = props.colLabels
      ? h(
          "div",
          { className: "tui-line tui-t-muted" },
          repeat(" ", lw ? lw + 1 : 0),
          props.colLabels.map(function (l, i) {
            return h("span", { key: i, style: { display: "inline-block", width: cols(cw) } }, props.colStep && i % props.colStep ? "" : String(l).slice(0, cw * (props.colStep || 1)));
          })
        )
      : null;
    var aria = (props.label ? props.label + ": " : "") + data.length + " rows by " + (data[0] ? data[0].length : 0) + " columns, low " + fmtNum(e[0]) + ", high " + fmtNum(e[1]);
    return h(
      "div",
      { className: cx("tui-heat", props.reveal !== false && "tui-chart--reveal", props.className), role: "img", "aria-label": aria, style: props.style },
      h(
        "div",
        { "aria-hidden": true },
        colLabels,
        lines,
        props.legend === false
          ? null
          : h(
              "div",
              { className: "tui-line tui-t-muted", style: { marginTop: rows(1) } },
              repeat(" ", lw ? lw + 1 : 0) + (props.lowLabel || "less") + " ",
              h("span", { style: { color: color } }, SHADES.slice(1).join("")),
              " " + (props.highLabel || "more")
            )
      )
    );
  }

  function Gauge(props) {
    var v = clamp(props.value || 0, 0, 1);
    var w = props.cols || 24;
    var th = (props.thresholds || []).slice().sort(function (a, b) { return a.at - b.at; });
    var hit = null;
    th.forEach(function (t) { if (v >= t.at) hit = t; });
    var tone = hit ? hit.tone : props.tone || "success";
    var word = hit ? hit.word : props.word;
    var filled = Math.round(v * w);
    var track = [];
    for (var i = 0; i < w; i++) {
      var mark = th.some(function (t) { return Math.round(t.at * w) === i; });
      track.push(i < filled ? "█" : mark ? "┊" : "░");
    }
    var fillStr = track.slice(0, filled).join("");
    var restStr = track.slice(filled).join("");
    return h(
      "div",
      {
        className: cx("tui-gauge", props.className),
        role: "meter",
        "aria-valuemin": 0,
        "aria-valuemax": 100,
        "aria-valuenow": Math.round(v * 100),
        "aria-valuetext": Math.round(v * 100) + "%" + (word ? ", " + word : ""),
        "aria-label": props.label,
        style: props.style
      },
      props.label != null ? h("span", { className: "tui-gauge__label" }, pad(props.label, props.labelCols || String(props.label).length) + " ") : null,
      h("span", { className: "tui-gauge__cap", "aria-hidden": true }, "▕"),
      h("span", { className: cx("tui-gauge__fill", TONES[tone]), "aria-hidden": true }, fillStr),
      h("span", { className: "tui-gauge__rest", "aria-hidden": true }, restStr),
      h("span", { className: "tui-gauge__cap", "aria-hidden": true }, "▏"),
      h("span", { className: "tui-gauge__value" }, pad(Math.round(v * 100) + "%", 5, "right")),
      word ? h("span", { className: TONES[tone] }, " " + word) : null
    );
  }

  // A number that rolls to its value over duration-slow; screen readers get the final value only.
  function useRolling(target, ms) {
    var st = useState(target);
    var shown = st[0];
    var from = useRef(target);
    useEffect(
      function () {
        if (reducedMotion() || typeof target !== "number" || typeof from.current !== "number") {
          st[1](target);
          from.current = target;
          return undefined;
        }
        var a = from.current, t0 = null, raf;
        function step(t) {
          if (t0 == null) t0 = t;
          var k = clamp((t - t0) / ms, 0, 1);
          var eased = 1 - Math.pow(1 - k, 3);
          st[1](a + (target - a) * eased);
          if (k < 1) raf = requestAnimationFrame(step);
          else from.current = target;
        }
        raf = requestAnimationFrame(step);
        return function () { cancelAnimationFrame(raf); from.current = target; };
      },
      [target]
    );
    return shown;
  }

  function Stat(props) {
    var size = props.size || 4;
    var digits = props.digits != null ? props.digits : typeof props.value === "number" && props.value % 1 ? 1 : 0;
    var rolled = useRolling(props.value, props.duration || 420);
    var fmt = props.format || function (v) {
      return typeof v === "number" ? v.toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits }) : String(v);
    };
    var finalText = fmt(props.value);
    var shown = typeof props.value === "number" ? fmt(rolled) : finalText;
    if (shown.length < finalText.length) shown = pad(shown, finalText.length, "right");
    var d = props.delta;
    var dTone = d == null ? null : props.deltaTone || (d === 0 ? "muted" : (d > 0) === (props.goodWhen !== "down") ? "success" : "error");
    var dText = d == null ? null : (d > 0 ? "↑ " : d < 0 ? "↓ " : "= ") + (typeof d === "number" ? fmtNum(Math.abs(d), props.deltaDigits) : d) + (props.deltaUnit || "");
    return h(
      "div",
      { className: cx("tui-stat", props.className), style: props.style },
      h("div", { className: "tui-line tui-t-muted" }, props.label),
      h(
        "div",
        { className: "tui-stat__value" },
        h("span", { "aria-hidden": true }, h(Text, { size: size, bold: true, tone: props.tone || "fg", className: "tui-stat__number" }, shown)),
        h("span", { className: "tui-sr" }, finalText + (props.unit ? " " + props.unit : "")),
        props.unit ? h("span", { "aria-hidden": true }, " ", h(Text, { size: "fine", tone: "muted", className: "tui-stat__unit" }, props.unit)) : null
      ),
      d != null || props.caption
        ? h(
            "div",
            { className: "tui-line" },
            d != null ? h("span", { className: TONES[dTone] }, dText) : null,
            props.caption ? h("span", { className: "tui-t-muted" }, (d != null ? " " : "") + props.caption) : null
          )
        : null,
      props.trend ? h("div", { className: "tui-line" }, h(Sparkline, { values: props.trend, cols: props.trendCols, color: props.trendColor, label: (props.label || "") + " trend" })) : null
    );
  }

  /* ------------------------------------------------------------------
   * Code. A small highlighter whose colours are the theme's own tones,
   * so code reads in every theme: keywords highlight, strings success,
   * numbers warning, functions info, types accent, comments muted.
   * ------------------------------------------------------------------ */
  function words(s) {
    var o = {};
    s.split(" ").forEach(function (w) { if (w) o[w] = true; });
    return o;
  }
  var C_KW = "break case catch class const continue default do else enum export extends finally for function if import in instanceof let new return static super switch this throw try typeof var void while with yield async await of from as interface type implements public private protected readonly declare namespace abstract";
  var LANGS = {
    js: { kw: words(C_KW), consts: words("true false null undefined NaN Infinity"), line: ["//"], block: ["/*", "*/"], quotes: "'\"`" },
    python: { kw: words("and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case self"), consts: words("True False None"), line: ["#"], triple: true, quotes: "'\"" },
    go: { kw: words("break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var"), consts: words("true false nil iota"), line: ["//"], block: ["/*", "*/"], quotes: "'\"`" },
    rust: { kw: words("as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while"), consts: words("true false None Some Ok Err"), line: ["//"], block: ["/*", "*/"], quotes: "\"" },
    shell: { kw: words("if then else elif fi for while until do done case esac in function return export local echo cd set unset source exit"), consts: words("true false"), line: ["#"], quotes: "'\"", vars: true },
    json: { kw: {}, consts: words("true false null"), line: [], quotes: "\"", keys: true },
    yaml: { kw: {}, consts: words("true false null yes no on off"), line: ["#"], quotes: "'\"", keys: true },
    toml: { kw: {}, consts: words("true false"), line: ["#"], quotes: "'\"", keys: true },
    css: { kw: words("@media @import @keyframes @font-face @supports !important"), consts: {}, line: [], block: ["/*", "*/"], quotes: "'\"", hyphen: true, props: true },
    html: { kw: {}, consts: {}, line: [], block: ["\x3C!--", "--\x3E"], quotes: "'\"", tags: true, hyphen: true },
    sql: { kw: words("select from where and or not insert into values update set delete create table index drop alter join left right inner outer on group by order limit as having distinct union primary key null is in like between case when then else end"), consts: words("true false"), line: ["--"], quotes: "'", ci: true },
    plain: { kw: {}, consts: {}, line: [], quotes: "" }
  };
  var LANG_ALIAS = { javascript: "js", jsx: "js", ts: "js", tsx: "js", typescript: "js", mjs: "js", cjs: "js", py: "python", rs: "rust", sh: "shell", bash: "shell", zsh: "shell", console: "shell", yml: "yaml", xml: "html", svg: "html", c: "js", h: "js", cpp: "js", java: "js", kotlin: "js", swift: "js", scss: "css", text: "plain", txt: "plain", md: "plain" };

  function langOf(l) {
    l = String(l || "plain").toLowerCase();
    return LANGS[LANG_ALIAS[l] || l] || LANGS.plain;
  }

  function langFromFile(file) {
    var m = /\.([a-z0-9]+)$/i.exec(file || "");
    return m ? m[1].toLowerCase() : "plain";
  }

  var TRIPLE_D = '"' + '"' + '"';
  var TRIPLE_S = "'" + "'" + "'";

  function tokenizeLine(line, L, st) {
    var out = [];
    function push(t, c) {
      if (!t) return;
      var last = out[out.length - 1];
      if (last && last[1] === c) last[0] += t;
      else out.push([t, c]);
    }
    var i = 0, n = line.length;
    while (i < n) {
      var rest = line.slice(i);
      if (st.block) {
        var end = rest.indexOf(st.block);
        if (end === -1) { push(rest, "com"); return out; }
        push(rest.slice(0, end + st.block.length), "com");
        i += end + st.block.length;
        st.block = null;
        continue;
      }
      if (st.str) {
        var e2 = rest.indexOf(st.str);
        if (e2 === -1) { push(rest, "str"); return out; }
        push(rest.slice(0, e2 + st.str.length), "str");
        i += e2 + st.str.length;
        st.str = null;
        continue;
      }
      if (L.block && rest.indexOf(L.block[0]) === 0) { st.block = L.block[1]; push(L.block[0], "com"); i += L.block[0].length; continue; }
      var lc = null;
      for (var k = 0; k < L.line.length; k++) if (rest.indexOf(L.line[k]) === 0) lc = L.line[k];
      if (lc && !(L.vars && i > 0 && /\S/.test(line.charAt(i - 1)))) { push(rest, "com"); return out; }
      if (L.triple && (rest.indexOf(TRIPLE_D) === 0 || rest.indexOf(TRIPLE_S) === 0)) {
        var q3 = rest.slice(0, 3);
        var close = rest.indexOf(q3, 3);
        if (close !== -1) { push(rest.slice(0, close + 3), "str"); i += close + 3; continue; }
        st.str = q3; push(rest, "str"); return out;
      }
      var ch = line.charAt(i);
      if (L.tags && ch === "<") {
        var tm = /^<\/?[A-Za-z][\w:-]*/.exec(rest);
        if (tm) { push(tm[0].charAt(1) === "/" ? "</" : "<", "pun"); push(tm[0].replace(/^<\/?/, ""), "kw"); i += tm[0].length; st.tag = true; continue; }
      }
      if (L.tags && st.tag && ch === ">") { push(">", "pun"); i++; st.tag = false; continue; }
      if (L.quotes && L.quotes.indexOf(ch) !== -1) {
        var j = i + 1;
        while (j < n && line.charAt(j) !== ch) j += line.charAt(j) === "\\" ? 2 : 1;
        var s = line.slice(i, Math.min(j + 1, n));
        push(s, L.keys && /^\s*:/.test(line.slice(j + 1)) ? "prop" : "str");
        i = j + 1;
        continue;
      }
      if (L.vars && ch === "$") {
        var vm = /^\$(\{[^}]*\}|\w+|.)/.exec(rest);
        push(vm[0], "type");
        i += vm[0].length;
        continue;
      }
      var prev = i ? line.charAt(i - 1) : "";
      var num = /^(0x[0-9a-fA-F_]+|\d[\d_]*(\.\d+)?([eE][+-]?\d+)?)/.exec(rest);
      if (num && !/[\w$]/.test(prev)) { push(num[0], "num"); i += num[0].length; continue; }
      var idm = (L.hyphen ? /^[@!A-Za-z_$][\w$-]*/ : /^[A-Za-z_$][\w$]*/).exec(rest);
      if (idm) {
        var w = idm[0];
        var key = L.ci ? w.toLowerCase() : w;
        var tail = line.slice(i + w.length);
        var cls = null;
        if (L.keys && /^\s*[:=]/.test(tail) && /^[\s-]*$/.test(line.slice(0, i))) cls = "prop";
        else if (L.kw[key]) cls = "kw";
        else if (L.consts[key]) cls = "num";
        else if (L.tags && st.tag) cls = "type";
        else if (L.props && /^\s*:/.test(tail) && /^\s*$/.test(line.slice(0, i))) cls = "prop";
        else if (/^\s*\(/.test(tail)) cls = "fn";
        else if (/^[A-Z][a-z0-9]/.test(w) && L !== LANGS.plain) cls = "type";
        push(w, cls);
        i += w.length;
        continue;
      }
      push(ch, /[{}()[\];,.:=<>+\-*/%&|!?^~]/.test(ch) ? "pun" : null);
      i++;
    }
    return out;
  }

  function highlightCode(code, lang) {
    var L = langOf(lang);
    var st = {};
    return String(code == null ? "" : code).replace(/\t/g, "    ").replace(/\n$/, "").split("\n").map(function (line) {
      return tokenizeLine(line, L, st);
    });
  }

  function renderTokens(toks) {
    return toks.map(function (t, i) {
      return t[1] ? h("span", { key: i, className: "tui-syn-" + t[1] }, t[0]) : t[0];
    });
  }

  function fileTitle(title) {
    if (!title) return null;
    var fi = fileIcon(title);
    return h("span", null, h(Icon, { name: fi[0], tone: fi[1] }), " " + title);
  }

  function CodeBlock(props) {
    var lang = props.language || langFromFile(props.title);
    var lines = highlightCode(props.code != null ? props.code : props.children, lang);
    var start = props.startLine || 1;
    var showNums = props.lineNumbers == null ? lines.length > 1 : props.lineNumbers;
    var marks = {};
    (props.highlight || []).forEach(function (n) { marks[n] = true; });
    var markers = props.markers || {};
    var hasMarkers = Object.keys(markers).length > 0;
    var nw = String(start + lines.length - 1).length;
    var body = h(
      "div",
      { className: "tui-code__scroll", tabIndex: 0, role: "region", "aria-label": props.title || (lang + " code") },
      h(
        "pre",
        { className: "tui-code__pre" },
        h(
          "code",
          null,
          lines.map(function (toks, i) {
            var n = start + i;
            var mark = markers[n];
            return h(
              "div",
              { key: i, className: cx("tui-code__line", marks[n] && "tui-code__line--hl") },
              showNums
                ? h(
                    "span",
                    { className: cx("tui-code__gutter", (marks[n] || mark) && "tui-code__gutter--on"), "aria-hidden": true },
                    hasMarkers ? (mark ? h("span", { className: TONES[mark.tone || "error"] }, (mark.char || "❱") + " ") : "  ") : null,
                    pad(n, nw, "right") + " │ "
                  )
                : null,
              h("span", { className: "tui-code__text" }, toks.length ? renderTokens(toks) : " ")
            );
          })
        )
      )
    );
    if (props.frame === false) {
      return h("div", { className: cx("tui-code tui-code--plain", props.className), style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style) }, body);
    }
    return h(
      Box,
      {
        variant: props.variant || "rounded",
        color: props.color || "border",
        title: fileTitle(props.title),
        subtitle: props.showLanguage === false ? null : String(lang).toLowerCase(),
        subtitleColor: "fg-muted",
        cols: props.cols,
        rows: props.rows,
        className: cx("tui-code", props.className),
        style: props.style
      },
      body
    );
  }

  /* Diff: a unified diff, or two texts compared line by line. */
  function lcsDiff(a, b) {
    var n = a.length, m = b.length, i, j;
    if (n * m > 400000) {
      return a.map(function (t) { return { t: "-", text: t }; }).concat(b.map(function (t) { return { t: "+", text: t }; }));
    }
    var dp = [];
    for (i = 0; i <= n; i++) {
      dp.push(new Array(m + 1));
      for (j = 0; j <= m; j++) dp[i][j] = 0;
    }
    for (i = n - 1; i >= 0; i--) for (j = m - 1; j >= 0; j--) dp[i][j] = a[i] === b[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
    var out = [];
    i = 0;
    j = 0;
    while (i < n && j < m) {
      if (a[i] === b[j]) { out.push({ t: " ", text: a[i] }); i++; j++; }
      else if (dp[i + 1][j] >= dp[i][j + 1]) { out.push({ t: "-", text: a[i] }); i++; }
      else { out.push({ t: "+", text: b[j] }); j++; }
    }
    while (i < n) out.push({ t: "-", text: a[i++] });
    while (j < m) out.push({ t: "+", text: b[j++] });
    return out;
  }

  function diffLines(props) {
    var out = [];
    if (props.patch != null) {
      var o = 0, nn = 0;
      String(props.patch).replace(/\n$/, "").split("\n").forEach(function (l) {
        if (/^(diff |index |--- |\+\+\+ )/.test(l)) return;
        var m = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/.exec(l);
        if (m) { o = +m[1]; nn = +m[2]; out.push({ t: "@", text: l }); return; }
        var t = l.charAt(0);
        if (t === "+") out.push({ t: "+", text: l.slice(1), n: nn++ });
        else if (t === "-") out.push({ t: "-", text: l.slice(1), o: o++ });
        else if (t === "\\") out.push({ t: "\\", text: l });
        else out.push({ t: " ", text: l.slice(1), o: o++, n: nn++ });
      });
      return out;
    }
    var all = lcsDiff(String(props.oldText || "").split("\n"), String(props.newText || "").split("\n"));
    var oo = 1, on = 1;
    all.forEach(function (d) {
      if (d.t === " ") { d.o = oo++; d.n = on++; }
      else if (d.t === "-") d.o = oo++;
      else d.n = on++;
    });
    var ctx = props.context == null ? 3 : props.context;
    var keep = all.map(function () { return false; });
    all.forEach(function (d, k) {
      if (d.t !== " ") for (var q = Math.max(0, k - ctx); q <= Math.min(all.length - 1, k + ctx); q++) keep[q] = true;
    });
    var prevKept = false;
    all.forEach(function (d, k) {
      if (keep[k]) {
        if (!prevKept) {
          var fo = null, fn2 = null;
          for (var q2 = k; q2 < all.length && keep[q2] && (fo == null || fn2 == null); q2++) {
            if (fo == null && all[q2].o != null) fo = all[q2].o;
            if (fn2 == null && all[q2].n != null) fn2 = all[q2].n;
          }
          out.push({ t: "@", text: "@@ -" + (fo || 0) + " +" + (fn2 || 0) + " @@" });
        }
        out.push(d);
      }
      prevKept = keep[k];
    });
    return out;
  }

  var DIFF_MARK = { "+": ["+", "success"], "-": ["-", "error"], " ": [" ", null], "@": ["", "info"], "\\": ["", "muted"] };

  function Diff(props) {
    var lines = diffLines(props);
    var lang = props.language || langFromFile(props.title);
    var L = langOf(lang);
    var nw = Math.max(2, lines.reduce(function (m, l) { return Math.max(m, String(l.o || "").length, String(l.n || "").length); }, 0));
    var adds = lines.filter(function (l) { return l.t === "+"; }).length;
    var dels = lines.filter(function (l) { return l.t === "-"; }).length;
    function cellText(l) {
      return renderTokens(tokenizeLine(l.text.replace(/\t/g, "    "), L, {}));
    }
    var rowsOut;
    if (props.split) {
      var pairs = [];
      for (var k = 0; k < lines.length; k++) {
        var l = lines[k];
        if (l.t === "-") {
          var dd = [], aa = [];
          while (k < lines.length && lines[k].t === "-") dd.push(lines[k++]);
          while (k < lines.length && lines[k].t === "+") aa.push(lines[k++]);
          k--;
          for (var q = 0; q < Math.max(dd.length, aa.length); q++) pairs.push([dd[q] || null, aa[q] || null]);
        } else if (l.t === "+") pairs.push([null, l]);
        else pairs.push([l, l]);
      }
      var half = props.cols ? Math.floor((props.cols - 5) / 2) : 40;
      rowsOut = pairs.map(function (p, i) {
        function side(sl, which) {
          var st = { width: cols(half) };
          if (!sl) return h("span", { className: "tui-diff__side tui-diff__side--empty", style: st }, " ");
          if (sl.t === "@" || sl.t === "\\") return h("span", { className: "tui-diff__side tui-t-info", style: st }, sl.text);
          var mk = DIFF_MARK[sl.t];
          var no = which === "old" ? sl.o : sl.n;
          return h(
            "span",
            { className: cx("tui-diff__side", sl.t === "+" && "tui-diff__line--add", sl.t === "-" && "tui-diff__line--del"), style: st },
            h("span", { className: "tui-diff__num", "aria-hidden": true }, pad(no || "", nw, "right") + " "),
            h("span", { className: cx("tui-diff__mark", TONES[mk[1]]) }, mk[0] + " "),
            cellText(sl)
          );
        }
        return h("div", { key: i, className: "tui-diff__row" }, side(p[0], "old"), h("span", { className: "tui-diff__split", "aria-hidden": true }, " │ "), side(p[1], "new"));
      });
    } else {
      rowsOut = lines.map(function (l, i) {
        var mk = DIFF_MARK[l.t] || DIFF_MARK[" "];
        if (l.t === "@" || l.t === "\\") {
          return h("div", { key: i, className: "tui-diff__row tui-diff__line--hunk" }, h("span", { className: TONES[mk[1]] }, repeat(" ", nw * 2 + 1) + l.text));
        }
        return h(
          "div",
          { key: i, className: cx("tui-diff__row", l.t === "+" && "tui-diff__line--add", l.t === "-" && "tui-diff__line--del") },
          h("span", { className: "tui-diff__num", "aria-hidden": true }, pad(l.o || "", nw, "right") + " " + pad(l.n || "", nw, "right")),
          h("span", { className: cx("tui-diff__mark", TONES[mk[1]]) }, " " + mk[0] + " "),
          cellText(l)
        );
      });
    }
    var body = h("div", { className: "tui-code__scroll", tabIndex: 0, role: "region", "aria-label": (props.title || "Diff") + ", " + adds + " added, " + dels + " removed" }, h("div", { className: "tui-diff__body" }, rowsOut));
    if (props.frame === false) {
      return h("div", { className: cx("tui-diff", props.className), style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style) }, body);
    }
    return h(
      Box,
      {
        variant: props.variant || "rounded",
        color: props.color || "border",
        title: fileTitle(props.title),
        subtitle: h("span", null, h("span", { className: "tui-t-success" }, "+" + adds), " ", h("span", { className: "tui-t-error" }, "-" + dels)),
        cols: props.cols,
        className: cx("tui-diff", props.className),
        style: props.style
      },
      body
    );
  }

  /* Log: terminal output with ANSI colours, following the tail. */
  var SGR_THEME = ["fg-muted", "error", "success", "warning", "accent", "highlight", "info", "fg"];
  var SGR_ANSI = ["ansi-black", "ansi-red", "ansi-green", "ansi-yellow", "ansi-blue", "ansi-magenta", "ansi-cyan", "ansi-white"];
  var SGR_BRIGHT = ["ansi-bright-black", "ansi-bright-red", "ansi-bright-green", "ansi-bright-yellow", "ansi-bright-blue", "ansi-bright-magenta", "ansi-bright-cyan", "ansi-bright-white"];

  function xterm256(n) {
    if (n < 232) {
      n -= 16;
      var lv = [0, 95, 135, 175, 215, 255];
      return "rgb(" + lv[Math.floor(n / 36)] + ", " + lv[Math.floor(n / 6) % 6] + ", " + lv[n % 6] + ")";
    }
    var g = 8 + (n - 232) * 10;
    return "rgb(" + g + ", " + g + ", " + g + ")";
  }

  function parseAnsi(text, palette) {
    var out = [];
    var st = {};
    var re = /\x1b\[([\d;]*)m/g;
    var last = 0, m;
    function named(i, bright) {
      if (palette === "ansi") return "var(--" + (bright ? SGR_BRIGHT : SGR_ANSI)[i] + ")";
      return "var(--" + SGR_THEME[i] + ")";
    }
    function flush(t) {
      if (!t) return;
      out.push({
        text: t,
        style: {
          color: st.fg,
          background: st.bg,
          fontWeight: st.bold ? 700 : undefined,
          fontStyle: st.italic ? "italic" : undefined,
          textDecoration: st.underline ? "underline" : undefined,
          opacity: st.dim ? 0.75 : undefined
        }
      });
    }
    while ((m = re.exec(text))) {
      flush(text.slice(last, m.index));
      last = re.lastIndex;
      var codes = m[1] === "" ? [0] : m[1].split(";").map(Number);
      for (var i = 0; i < codes.length; i++) {
        var c = codes[i];
        if (c === 0) st = {};
        else if (c === 1) st.bold = true;
        else if (c === 2) st.dim = true;
        else if (c === 3) st.italic = true;
        else if (c === 4) st.underline = true;
        else if (c === 22) { st.bold = false; st.dim = false; }
        else if (c === 23) st.italic = false;
        else if (c === 24) st.underline = false;
        else if (c >= 30 && c <= 37) st.fg = named(c - 30, false);
        else if (c >= 90 && c <= 97) st.fg = named(c - 90, true);
        else if (c === 39) st.fg = undefined;
        else if (c >= 40 && c <= 47) st.bg = named(c - 40, false);
        else if (c >= 100 && c <= 107) st.bg = named(c - 100, true);
        else if (c === 49) st.bg = undefined;
        else if ((c === 38 || c === 48) && codes[i + 1] === 5) {
          var nn = codes[i + 2];
          var col = nn < 8 ? named(nn, false) : nn < 16 ? named(nn - 8, true) : xterm256(nn);
          if (c === 38) st.fg = col; else st.bg = col;
          i += 2;
        } else if ((c === 38 || c === 48) && codes[i + 1] === 2) {
          var rgbv = "rgb(" + codes[i + 2] + ", " + codes[i + 3] + ", " + codes[i + 4] + ")";
          if (c === 38) st.fg = rgbv; else st.bg = rgbv;
          i += 4;
        }
      }
    }
    flush(text.slice(last));
    return out;
  }

  var LOG_LEVELS = { debug: ["DEBU", "muted"], info: ["INFO", "info"], warn: ["WARN", "warning"], error: ["ERRO", "error"], fatal: ["FATA", "error"] };

  function highlightMatches(text, q, key) {
    if (!q) return text;
    var lower = text.toLowerCase(), ql = q.toLowerCase(), out = [], at = 0, k = 0, idx;
    while ((idx = lower.indexOf(ql, at)) !== -1) {
      if (idx > at) out.push(text.slice(at, idx));
      out.push(h("mark", { key: key + "m" + k++, className: "tui-match" }, text.slice(idx, idx + q.length)));
      at = idx + q.length;
    }
    out.push(text.slice(at));
    return out;
  }

  function Log(props) {
    var raw = props.lines == null ? [] : typeof props.lines === "string" ? props.lines.replace(/\n$/, "").split("\n") : props.lines;
    var ref = useRef(null);
    var stuck = useRef(true);
    var seen = useRef(raw.length);
    var unseen = useState(0);
    var follow = props.follow !== false;
    useLayoutEffect(
      function () {
        var el = ref.current;
        if (!el) return;
        if (follow && stuck.current) {
          el.scrollTop = el.scrollHeight;
          seen.current = raw.length;
          if (unseen[0]) unseen[1](0);
        } else if (raw.length > seen.current) unseen[1](raw.length - seen.current);
      },
      [raw.length, follow]
    );
    function onScroll() {
      var el = ref.current;
      stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < CH;
      if (stuck.current) {
        seen.current = raw.length;
        if (unseen[0]) unseen[1](0);
      }
    }
    var nw = String(raw.length).length;
    var filter = props.filter;
    var shown = raw.map(function (l, i) { return [l, i]; });
    if (filter && props.filterMode === "hide") {
      shown = shown.filter(function (p) {
        var t = typeof p[0] === "string" ? p[0] : p[0].text || "";
        return t.replace(/\x1b\[[\d;]*m/g, "").toLowerCase().indexOf(filter.toLowerCase()) !== -1;
      });
    }
    return h(
      "div",
      { className: cx("tui-log", props.className), style: merge({ height: props.rows ? rows(props.rows) : undefined, width: props.cols ? cols(props.cols) : undefined }, props.style) },
      h(
        "div",
        { className: "tui-log__scroll", ref: ref, onScroll: onScroll, role: "log", "aria-label": props.label || "Log", tabIndex: 0 },
        shown.map(function (p) {
          var l = p[0], i = p[1];
          var obj = typeof l === "string" ? { text: l } : l;
          var lvl = obj.level && LOG_LEVELS[obj.level];
          var parts = parseAnsi(obj.text || "", props.palette);
          return h(
            "div",
            { key: i, className: cx("tui-log__line", props.wrap && "tui-log__line--wrap", i >= seen.current && "tui-log__line--new") },
            props.lineNumbers ? h("span", { className: "tui-log__num", "aria-hidden": true }, pad(i + 1, nw, "right") + " ") : null,
            obj.time ? h("span", { className: "tui-t-muted" }, obj.time + " ") : null,
            lvl ? h("span", { className: cx("tui-bold", TONES[lvl[1]]) }, lvl[0] + " ") : null,
            parts.map(function (s, k) { return h("span", { key: k, style: s.style }, highlightMatches(s.text, filter, i + "-" + k)); }),
            obj.fields
              ? Object.keys(obj.fields).map(function (fk) {
                  return h("span", { key: "f" + fk }, " ", h("span", { className: "tui-t-muted" }, fk + "="), String(obj.fields[fk]));
                })
              : null
          );
        })
      ),
      unseen[0] > 0
        ? h(
            "button",
            {
              type: "button",
              className: "tui-log__jump",
              onClick: function () {
                stuck.current = true;
                ref.current.scrollTop = ref.current.scrollHeight;
                seen.current = raw.length;
                unseen[1](0);
              }
            },
            "↓ " + unseen[0] + " new"
          )
        : null
    );
  }

  /* Traceback: Rich's exception view. Frames, their source, the error line. */
  function Traceback(props) {
    var frames = props.frames || [];
    var err = props.error || {};
    return h(
      "div",
      { className: cx("tui-traceback", props.className), role: "group", "aria-label": (err.type || "Error") + ": " + (err.message || ""), style: props.style },
      h(
        Box,
        { variant: "rounded", color: "error", title: h("span", { className: "tui-t-error tui-bold" }, props.title || "Traceback (most recent call last)"), cols: props.cols, padX: 1, padY: 1 },
        frames.map(function (f, i) {
          var src = f.source || {};
          var lines = src.lines || [];
          var markers = {};
          markers[f.line] = { tone: "error", char: "❱" };
          return h(
            "div",
            { key: i, className: "tui-traceback__frame", style: i ? { marginTop: rows(1) } : null },
            h(
              "div",
              { className: "tui-line" },
              h("span", { className: "tui-t-info" }, f.file),
              h("span", { className: "tui-t-muted" }, ":"),
              h("span", { className: "tui-t-warning" }, String(f.line)),
              h("span", { className: "tui-t-muted" }, " in "),
              h("span", { className: "tui-t-success" }, f.fn || "<module>")
            ),
            lines.length
              ? h(CodeBlock, { frame: false, code: lines.join("\n"), language: f.language || langFromFile(f.file), startLine: src.start || f.line, lineNumbers: true, markers: markers, highlight: [f.line] })
              : null
          );
        })
      ),
      h(
        "div",
        { className: "tui-line" },
        h("span", { className: "tui-t-error tui-bold" }, (err.type || "Error") + ": "),
        h("span", null, err.message || "")
      )
    );
  }

  /* ------------------------------------------------------------------
   * Markdown, drawn the way Glamour's dark style draws it. The text only
   * ever becomes React elements: no HTML in it is parsed or run.
   * ------------------------------------------------------------------ */
  var MD_INLINE = /(`+)([\s\S]*?)\1|\*\*([^*]+)\*\*|__([^_]+)__|~~([^~]+)~~|\*([^*\s][^*]*)\*|\b_([^_\s][^_]*)_\b|!\[([^\]]*)\]\(([^)]*)\)|\[([^\]]+)\]\(([^)\s]+)(?:\s+"[^"]*")?\)|(https?:\/\/[^\s)]+)/g;

  function mdInline(text, key) {
    var out = [];
    var re = new RegExp(MD_INLINE.source, "g");
    var last = 0, m, k = 0;
    while ((m = re.exec(text))) {
      if (m[0] === "") { re.lastIndex++; continue; }
      if (m.index > last) out.push(text.slice(last, m.index));
      var kk = key + "-" + k++;
      if (m[1]) out.push(h("code", { key: kk, className: "tui-md__code" }, " " + m[2] + " "));
      else if (m[3] || m[4]) out.push(h("strong", { key: kk, className: "tui-bold" }, mdInline(m[3] || m[4], kk)));
      else if (m[5]) out.push(h("s", { key: kk, className: "tui-md__strike" }, mdInline(m[5], kk)));
      else if (m[6] || m[7]) out.push(h("em", { key: kk, className: "tui-italic" }, mdInline(m[6] || m[7], kk)));
      else if (m[9] != null) out.push(h("span", { key: kk, className: "tui-t-muted" }, "[image: " + (m[8] || m[9]) + "]"));
      else if (m[10]) {
        var href = m[11];
        var safe = /^(https?:|mailto:|#)/i.test(href);
        out.push(
          h(
            "span",
            { key: kk },
            safe
              ? h("a", { href: href, className: "tui-md__link", target: /^https?:/i.test(href) ? "_blank" : undefined, rel: "noreferrer" }, mdInline(m[10], kk))
              : h("span", { className: "tui-md__link" }, mdInline(m[10], kk)),
            m[10] !== href && /^https?:/i.test(href) ? h("span", { className: "tui-t-muted" }, " " + href) : null
          )
        );
      } else if (m[12]) out.push(h("a", { key: kk, href: m[12], className: "tui-md__link", target: "_blank", rel: "noreferrer" }, m[12]));
      last = re.lastIndex;
    }
    if (last < text.length) out.push(text.slice(last));
    return out;
  }

  function mdBlocks(src) {
    var lines = String(src || "").replace(/\r\n?/g, "\n").replace(/\t/g, "    ").split("\n");
    var blocks = [];
    var i = 0;
    var LIST = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
    function isTableSep(l) { return /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-{2,}:?\s*)*\|?\s*$/.test(l); }
    function cells(l) { return l.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map(function (c) { return c.trim(); }); }
    while (i < lines.length) {
      var l = lines[i];
      var fm = /^\s*(```|~~~)\s*([\w+-]*)/.exec(l);
      if (fm) {
        var code = [];
        i++;
        while (i < lines.length && lines[i].trim().indexOf(fm[1]) !== 0) code.push(lines[i++]);
        i++;
        blocks.push({ t: "code", lang: fm[2], text: code.join("\n") });
        continue;
      }
      if (!l.trim()) { i++; continue; }
      var hm = /^(#{1,6})\s+(.*?)\s*#*\s*$/.exec(l);
      if (hm) { blocks.push({ t: "h", level: hm[1].length, text: hm[2] }); i++; continue; }
      if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(l)) { blocks.push({ t: "hr" }); i++; continue; }
      if (/^\s*>/.test(l)) {
        var q = [];
        while (i < lines.length && /^\s*>/.test(lines[i])) q.push(lines[i++].replace(/^\s*>\s?/, ""));
        blocks.push({ t: "quote", children: mdBlocks(q.join("\n")) });
        continue;
      }
      if (l.indexOf("|") !== -1 && i + 1 < lines.length && isTableSep(lines[i + 1])) {
        var head = cells(l);
        var aligns = cells(lines[i + 1]).map(function (c) { return /:$/.test(c) ? (/^:/.test(c) ? "center" : "right") : "left"; });
        i += 2;
        var body = [];
        while (i < lines.length && lines[i].indexOf("|") !== -1 && lines[i].trim()) body.push(cells(lines[i++]));
        blocks.push({ t: "table", head: head, aligns: aligns, rows: body });
        continue;
      }
      if (LIST.test(l)) {
        var items = [];
        while (i < lines.length) {
          var im = LIST.exec(lines[i]);
          if (!im) {
            if (lines[i].trim() && /^\s{2,}/.test(lines[i]) && items.length) {
              items[items.length - 1].text += " " + lines[i].trim();
              i++;
              continue;
            }
            break;
          }
          var task = /^\[([ xX])\]\s+(.*)$/.exec(im[3]);
          items.push({ depth: Math.floor(im[1].length / 2), ordered: /\d/.test(im[2]), num: parseInt(im[2], 10), text: task ? task[2] : im[3], task: task ? task[1] !== " " : null });
          i++;
        }
        blocks.push({ t: "list", items: items });
        continue;
      }
      var para = [];
      while (i < lines.length && lines[i].trim() && !/^(#{1,6}\s|\s*>|\s*```|\s*~~~)/.test(lines[i]) && !LIST.test(lines[i])) para.push(lines[i++].trim());
      if (!para.length) para.push(lines[i++].trim());
      blocks.push({ t: "p", text: para.join(" ") });
    }
    return blocks;
  }

  function mdRender(blocks, width, key) {
    return blocks.map(function (b, bi) {
      var k = key + "." + bi;
      var gap = bi ? { marginTop: rows(1) } : null;
      if (b.t === "h") {
        if (b.level === 1) {
          return h("div", { key: k, className: "tui-md__h1", style: gap, role: "heading", "aria-level": 1 }, h("span", { className: "tui-md__h1-run" }, " ", mdInline(b.text, k), " "));
        }
        return h(
          "div",
          { key: k, className: cx("tui-md__h", "tui-md__h" + b.level), style: gap, role: "heading", "aria-level": b.level },
          h("span", { "aria-hidden": true }, repeat("#", b.level) + " "),
          mdInline(b.text, k)
        );
      }
      if (b.t === "p") return h("p", { key: k, className: "tui-md__p", style: gap }, mdInline(b.text, k));
      if (b.t === "hr") return h("div", { key: k, className: "tui-md__hr", role: "separator", style: gap }, repeat("─", width || 40));
      if (b.t === "code") {
        return h("div", { key: k, className: "tui-md__codeblock", style: gap }, h(CodeBlock, { frame: false, code: b.text, language: b.lang || "plain", lineNumbers: false }));
      }
      if (b.t === "quote") return h("blockquote", { key: k, className: "tui-md__quote", style: gap }, mdRender(b.children, width ? width - 2 : null, k));
      if (b.t === "list") {
        var counters = {};
        return h(
          "ul",
          { key: k, className: "tui-md__list", style: gap },
          b.items.map(function (it, ii) {
            Object.keys(counters).forEach(function (d) { if (+d > it.depth) delete counters[d]; });
            if (it.ordered && counters[it.depth] == null) counters[it.depth] = it.num || 1;
            var bullet = it.task != null ? (it.task ? "[✓] " : "[ ] ") : it.ordered ? counters[it.depth] + ". " : "• ";
            if (it.ordered) counters[it.depth]++;
            return h(
              "li",
              { key: ii, className: "tui-md__li", style: { paddingLeft: cols(it.depth * 2 + bullet.length) } },
              h(
                "span",
                { className: cx("tui-md__bullet", it.task === true && "tui-t-success"), style: { marginLeft: cols(-bullet.length) } },
                it.task != null ? h("span", { className: "tui-sr" }, it.task ? "done: " : "to do: ") : null,
                h("span", { "aria-hidden": true }, bullet)
              ),
              h("span", { className: it.task ? "tui-t-muted" : null }, mdInline(it.text, k + "-" + ii))
            );
          })
        );
      }
      if (b.t === "table") {
        var ncol = b.head.length;
        var plain = function (s) { return String(s || "").replace(/`([^`]*)`/g, " $1 ").replace(/\*\*|__|~~/g, ""); };
        var wds = b.head.map(function (c, ci) {
          return [c].concat(b.rows.map(function (r) { return r[ci] || ""; })).reduce(function (m, s) { return Math.max(m, plain(s).length); }, 0);
        });
        var rowEl = function (r, isHead, ri) {
          var parts = [];
          for (var ci = 0; ci < ncol; ci++) {
            if (ci) parts.push(h("span", { key: "s" + ci, className: "tui-t-border", "aria-hidden": true }, " │ "));
            parts.push(
              h(
                "span",
                { key: "c" + ci, role: isHead ? "columnheader" : "cell", className: isHead ? "tui-bold" : null, style: { display: "inline-block", width: cols(wds[ci]), textAlign: b.aligns[ci] } },
                isHead ? plain(r[ci]) : mdInline(r[ci] || "", k + "r" + ri + "c" + ci)
              )
            );
          }
          return h("div", { key: ri, className: "tui-line", role: "row" }, parts);
        };
        var sep = h("div", { key: "sep", className: "tui-line tui-t-border", "aria-hidden": true }, wds.map(function (w) { return repeat("─", w); }).join("─┼─"));
        return h("div", { key: k, className: "tui-md__table", role: "table", style: gap }, rowEl(b.head, true, "h"), sep, b.rows.map(function (r, ri) { return rowEl(r, false, ri); }));
      }
      return null;
    });
  }

  function Markdown(props) {
    var src = props.source != null ? props.source : props.children;
    return h(
      "div",
      { className: cx("tui-md", props.className), style: merge(props.cols ? { width: cols(props.cols) } : {}, props.style) },
      mdRender(mdBlocks(src), props.cols, "md")
    );
  }

  /* ------------------------------------------------------------------
   * BlockText: letters drawn in pixels on the grid. At scale 1 a pixel
   * is half a cell (9 x 9 px: ▀ ▄ █); at scale 2 it is two whole cells.
   * ------------------------------------------------------------------ */
  var FONT5 = {"A":[14,17,31,17,17],"B":[30,17,30,17,30],"C":[15,16,16,16,15],"D":[30,17,17,17,30],"E":[31,16,30,16,31],"F":[31,16,30,16,16],"G":[15,16,23,17,14],"H":[17,17,31,17,17],"I":[31,4,4,4,31],"J":[7,1,1,17,14],"K":[17,18,28,18,17],"L":[16,16,16,16,31],"M":[17,27,21,17,17],"N":[17,25,21,19,17],"O":[14,17,17,17,14],"P":[30,17,30,16,16],"Q":[14,17,21,18,13],"R":[30,17,30,18,17],"S":[15,16,14,1,30],"T":[31,4,4,4,4],"U":[17,17,17,17,14],"V":[17,17,17,10,4],"W":[17,17,21,27,17],"X":[17,10,4,10,17],"Y":[17,10,4,4,4],"Z":[31,2,4,8,31],"0":[14,19,21,25,14],"1":[4,12,4,4,14],"2":[14,17,6,8,31],"3":[30,1,14,1,30],"4":[17,17,31,1,1],"5":[31,16,30,1,30],"6":[14,16,30,17,14],"7":[31,1,2,4,4],"8":[14,17,14,17,14],"9":[14,17,15,1,14],".":[0,0,0,0,4],",":[0,0,0,4,8],"!":[4,4,4,0,4],"?":[14,17,6,0,4],"-":[0,0,14,0,0],"_":[0,0,0,0,31],":":[0,4,0,4,0],"/":[1,2,4,8,16],">":[8,4,2,4,8],"<":[2,4,8,4,2],"(":[2,4,4,4,2],")":[8,4,4,4,8],"+":[0,4,14,4,0],"=":[0,31,0,31,0],"#":[10,31,10,31,10],"*":[0,10,4,10,0],"'":[4,4,0,0,0],"@":[14,23,21,22,15],"&":[12,18,12,18,13],"|":[4,4,4,4,4]};

  function blockRows(text, scale) {
    var chars = String(text).toUpperCase().split("");
    var px = [[], [], [], [], []];
    chars.forEach(function (ch, ci) {
      var g = FONT5[ch] || (ch === " " ? [0, 0, 0, 0, 0] : FONT5["?"]);
      var wide = ch === " " ? 3 : 5;
      for (var r = 0; r < 5; r++) {
        for (var c = 0; c < wide; c++) px[r].push((g[r] >> (4 - c)) & 1);
        if (ci < chars.length - 1) px[r].push(0);
      }
    });
    var out = [];
    if (scale === 2) {
      for (var r2 = 0; r2 < 5; r2++) out.push(px[r2].map(function (b) { return b ? "██" : "  "; }).join(""));
      return out;
    }
    for (var r3 = 0; r3 < 5; r3 += 2) {
      var top = px[r3];
      var bot = px[r3 + 1] || top.map(function () { return 0; });
      out.push(top.map(function (b, i) { return b && bot[i] ? "█" : b ? "▀" : bot[i] ? "▄" : " "; }).join(""));
    }
    return out;
  }

  function BlockText(props) {
    var text = props.text != null ? props.text : props.children;
    var lines = blockRows(text, props.scale === 2 ? 2 : 1);
    function layer(cls, color) {
      return h(
        "div",
        { className: cls, "aria-hidden": true, style: { color: colorValue(color) } },
        lines.map(function (l, i) { return h("div", { key: i, className: "tui-line" }, l); })
      );
    }
    return h(
      "div",
      { className: cx("tui-blocktext", props.scale === 2 && "tui-blocktext--scale-2", props.shadow && "tui-blocktext--shadow", props.reveal && "tui-blocktext--reveal", props.className), role: "img", "aria-label": String(text), style: props.style },
      props.shadow ? layer("tui-blocktext__shadow", props.shadowColor || "border") : null,
      layer("tui-blocktext__face", props.color || "accent")
    );
  }

  /* ------------------------------------------------------------------
   * Commands. A fuzzy finder in the manner of fzf, and a which-key panel
   * that lists the keys you can press next.
   * ------------------------------------------------------------------ */

  // Subsequence match. Consecutive letters and word starts score higher; returns null or {score, hits}.
  function fuzzyMatch(q, text) {
    if (!q) return { score: 0, hits: [] };
    var t = String(text), tl = t.toLowerCase(), ql = q.toLowerCase().replace(/\s+/g, "");
    var hits = [], score = 0, ti = 0, prev = -2;
    for (var qi = 0; qi < ql.length; qi++) {
      var found = -1;
      // prefer a word start ahead of a plain hit
      for (var j = ti; j < tl.length; j++) {
        if (tl.charAt(j) !== ql.charAt(qi)) continue;
        if (found === -1) found = j;
        if (j === 0 || /[\s\-_/.:]/.test(t.charAt(j - 1)) || (t.charAt(j) !== tl.charAt(j) && t.charAt(j - 1) === tl.charAt(j - 1))) { found = j; break; }
        if (j === prev + 1) { found = j; break; }
      }
      if (found === -1) return null;
      var bonus = 1;
      if (found === prev + 1) bonus += 4;
      if (found === 0 || /[\s\-_/.:]/.test(t.charAt(found - 1))) bonus += 3;
      score += bonus;
      hits.push(found);
      prev = found;
      ti = found + 1;
    }
    score -= (t.length - ql.length) * 0.02;
    return { score: score, hits: hits };
  }

  function markHits(text, hits) {
    if (!hits || !hits.length) return text;
    var set = {};
    hits.forEach(function (i) { set[i] = true; });
    var out = [], run = "", on = false;
    for (var i = 0; i < text.length; i++) {
      var hit = !!set[i];
      if (hit !== on && run) { out.push(on ? h("span", { key: i, className: "tui-palette__hit" }, run) : run); run = ""; }
      on = hit;
      run += text.charAt(i);
    }
    if (run) out.push(on ? h("span", { key: "end", className: "tui-palette__hit" }, run) : run);
    return out;
  }

  function matchKey(e, spec) {
    if (!spec) return false;
    var parts = String(spec).toLowerCase().split("+");
    var key = parts.pop();
    var want = { ctrl: false, meta: false, alt: false, shift: false };
    parts.forEach(function (p) { if (p === "mod") want[/Mac|iPhone|iPad/.test(navigator.platform) ? "meta" : "ctrl"] = true; else want[p] = true; });
    if (e.ctrlKey !== want.ctrl || e.metaKey !== want.meta || e.altKey !== want.alt) return false;
    if (want.shift && !e.shiftKey) return false;
    return String(e.key).toLowerCase() === key;
  }

  function CommandPalette(props) {
    var commands = props.commands || [];
    var inline = !!props.inline;
    var openState = useState(!!props.defaultOpen);
    var open = inline || (props.open != null ? props.open : openState[0]);
    var q = useState(props.defaultQuery || "");
    var cur = useState(0);
    var input = useRef(null);
    var listRef = useRef(null);
    var max = props.maxRows || 8;

    function setOpen(v) {
      if (props.open == null) openState[1](v);
      if (!v && props.onClose) props.onClose();
      if (v && props.onOpen) props.onOpen();
    }

    useEffect(
      function () {
        if (inline || !props.hotkey) return undefined;
        function onKey(e) {
          if (matchKey(e, props.hotkey)) { e.preventDefault(); setOpen(!open); }
        }
        document.addEventListener("keydown", onKey);
        return function () { document.removeEventListener("keydown", onKey); };
      },
      [open, props.hotkey, inline]
    );
    useEffect(
      function () {
        if (open && input.current && props.autoFocus !== false) input.current.focus();
        if (open) { q[1](props.defaultQuery || ""); cur[1](0); }
      },
      [open]
    );

    var results = [];
    commands.forEach(function (c, i) {
      var m = fuzzyMatch(q[0], c.label);
      var m2 = !m && c.keywords ? fuzzyMatch(q[0], c.keywords) : null;
      if (m || m2) results.push({ c: c, i: i, score: m ? m.score : m2.score - 2, hits: m ? m.hits : [] });
    });
    if (q[0]) results.sort(function (a, b) { return b.score - a.score || a.i - b.i; });
    var cursor = clamp(cur[0], 0, Math.max(0, results.length - 1));

    useLayoutEffect(
      function () {
        var el = listRef.current;
        if (!el) return;
        var top = cursor * CH;
        if (top < el.scrollTop) el.scrollTop = top;
        else if (top + CH > el.scrollTop + el.clientHeight) el.scrollTop = top + CH - el.clientHeight;
      },
      [cursor]
    );

    function run(r) {
      if (!r) return;
      if (props.onRun) props.onRun(r.c);
      if (r.c.run) r.c.run();
      if (!inline && props.closeOnRun !== false) setOpen(false);
    }
    function onKey(e) {
      var n = results.length;
      var k = e.key;
      if (k === "ArrowDown" || (e.ctrlKey && (k === "n" || k === "j"))) { e.preventDefault(); cur[1]((cursor + 1) % Math.max(1, n)); }
      else if (k === "ArrowUp" || (e.ctrlKey && (k === "p" || k === "k"))) { e.preventDefault(); cur[1]((cursor - 1 + n) % Math.max(1, n)); }
      else if (k === "PageDown") { e.preventDefault(); cur[1](Math.min(n - 1, cursor + max)); }
      else if (k === "PageUp") { e.preventDefault(); cur[1](Math.max(0, cursor - max)); }
      else if (k === "Enter") { e.preventDefault(); run(results[cursor]); }
      else if (k === "Escape") { e.preventDefault(); if (q[0] && props.escapeClears !== false) { q[1](""); cur[1](0); } else if (!inline) setOpen(false); }
    }
    if (!open) return null;
    var width = props.cols || 56;
    var count = results.length + "/" + commands.length;
    var listId = "tui-palette-" + (props.id || "list");
    var panel = h(
      Box,
      { variant: "rounded", color: "accent", title: props.title || null, cols: width, padX: 1, fill: "bg", elevated: !inline, className: "tui-palette__box" },
      h(
        "div",
        { className: "tui-palette__prompt" },
        h("span", { className: "tui-t-highlight", "aria-hidden": true }, (props.prompt || ">") + " "),
        h("input", {
          ref: input,
          className: "tui-palette__input",
          value: q[0],
          placeholder: props.placeholder || "Type a command",
          spellCheck: false,
          autoComplete: "off",
          role: "combobox",
          "aria-expanded": true,
          "aria-controls": listId,
          "aria-activedescendant": results.length ? listId + "-" + cursor : undefined,
          "aria-label": props.label || "Command",
          onChange: function (e) { q[1](e.target.value); cur[1](0); },
          onKeyDown: onKey
        }),
        h("span", { className: "tui-palette__count", "aria-live": "polite" }, count)
      ),
      h("div", { className: "tui-palette__rule", "aria-hidden": true }),
      h(
        "div",
        { className: "tui-palette__list", id: listId, role: "listbox", ref: listRef, style: { maxHeight: rows(max) } },
        results.length
          ? h("span", { className: "tui-palette__bar", "aria-hidden": true, style: { transform: "translateY(" + cursor * CH + "px)" } })
          : null,
        results.length
          ? results.map(function (r, i) {
              var c = r.c;
              return h(
                "div",
                {
                  key: c.id || c.label,
                  id: listId + "-" + i,
                  role: "option",
                  "aria-selected": i === cursor,
                  className: cx("tui-palette__item", i === cursor && "tui-palette__item--cursor"),
                  onMouseMove: function () { if (i !== cursor) cur[1](i); },
                  onMouseDown: function (e) { e.preventDefault(); },
                  onClick: function () { run(r); }
                },
                h("span", { className: "tui-palette__sel", "aria-hidden": true }, i === cursor ? "▌ " : "  "),
                c.icon ? h(Icon, { name: c.icon, tone: i === cursor ? "highlight" : "muted" }) : null,
                c.icon ? h("span", null, " ") : null,
                h("span", { className: "tui-palette__label" }, markHits(c.label, r.hits)),
                c.group ? h("span", { className: "tui-palette__group" }, " " + c.group) : null,
                c.shortcut ? h("span", { className: "tui-palette__shortcut" }, h(Kbd, { keys: c.shortcut })) : null
              );
            })
          : h("div", { className: "tui-line tui-t-muted", style: { paddingLeft: cols(2) } }, props.emptyText || "No matches")
      )
    );
    if (inline) return h("div", { className: cx("tui-palette tui-palette--inline", props.className), style: props.style }, panel);
    return h(
      "div",
      {
        className: cx("tui-palette", props.className),
        onMouseDown: function (e) { if (e.target === e.currentTarget) setOpen(false); },
        style: props.style
      },
      h("div", { className: "tui-palette__panel", role: "dialog", "aria-modal": true, "aria-label": props.label || "Command palette" }, panel)
    );
  }

  /* WhichKey: press a leader, see the next keys. Groups open, actions run. */
  function keyLabel(k) {
    return k === " " ? "spc" : k === "Tab" ? "tab" : k === "Enter" ? "ret" : k === "Escape" ? "esc" : k;
  }

  function WhichKey(props) {
    var map = props.keymap || {};
    var leader = props.leader == null ? " " : props.leader;
    var pathState = useState(props.defaultPath || null);
    var path = props.path !== undefined ? props.path : pathState[0];
    var pending = useRef(null);
    var shown = useState(!!props.defaultPath);
    var delay = props.delay == null ? 300 : props.delay;

    function setPath(p) {
      if (props.path === undefined) pathState[1](p);
      if (props.onPathChange) props.onPathChange(p);
      clearTimeout(pending.current);
      if (p == null) shown[1](false);
      else if (props.inline || delay === 0 || shown[0]) shown[1](true);
      else pending.current = setTimeout(function () { shown[1](true); }, delay);
    }
    function nodeAt(p) {
      var n = { children: map };
      for (var i = 0; p && i < p.length; i++) n = n.children && n.children[p[i]];
      return n;
    }
    useEffect(
      function () {
        function onKey(e) {
          if (e.defaultPrevented || isTyping(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
          if (path == null) {
            if (e.key === leader) { e.preventDefault(); setPath([]); }
            return;
          }
          e.preventDefault();
          if (e.key === "Escape") { setPath(null); return; }
          if (e.key === "Backspace") { setPath(path.length ? path.slice(0, -1) : null); return; }
          var node = nodeAt(path);
          var next = node && node.children && node.children[e.key];
          if (!next) { if (props.onMiss) props.onMiss(path.concat(e.key)); setPath(null); return; }
          if (next.children) setPath(path.concat(e.key));
          else {
            setPath(null);
            if (next.run) next.run();
            if (props.onRun) props.onRun(path.concat(e.key), next);
          }
        }
        document.addEventListener("keydown", onKey);
        return function () { document.removeEventListener("keydown", onKey); clearTimeout(pending.current); };
      },
      [path, leader, map]
    );
    var visible = path != null && (shown[0] || props.inline);
    if (!visible) {
      return props.hint === false ? null : h("div", { className: cx("tui-whichkey tui-whichkey--idle", props.className), style: props.style }, h("span", { className: "tui-help__key" }, keyLabel(leader)), h("span", { className: "tui-help__desc" }, " " + (props.hintText || "commands")));
    }
    var node = nodeAt(path) || {};
    var entries = Object.keys(node.children || {}).map(function (k) { return [k, node.children[k]]; });
    var colW = props.colCols || 22;
    var width = props.cols || 66;
    var perRow = Math.max(1, Math.floor((width - 2) / colW));
    var crumbs = [keyLabel(leader)].concat(path.map(keyLabel)).join(" ");
    var title = path.length ? nodeAt(path).label || crumbs : props.title || "Leader";
    return h(
      "div",
      { className: cx("tui-whichkey", props.className), style: props.style, role: "dialog", "aria-label": "Keys for " + title },
      h(
        Box,
        { variant: "rounded", color: "accent", title: h("span", { className: "tui-bold" }, title), subtitle: crumbs, subtitleColor: "fg-muted", cols: width, padX: 1, fill: "bg" },
        h(
          "div",
          { className: "tui-whichkey__grid", style: { gridTemplateColumns: "repeat(" + perRow + ", " + cols(colW) + ")" } },
          entries.map(function (en) {
            var group = !!en[1].children;
            return h(
              "div",
              { key: en[0], className: "tui-whichkey__item" },
              h("span", { className: "tui-whichkey__key" }, keyLabel(en[0])),
              h("span", { className: "tui-t-faint", "aria-hidden": true }, " → "),
              h("span", { className: group ? "tui-t-accent" : null }, (group ? "+" : "") + (en[1].label || "")),
              h("span", { className: "tui-sr" }, group ? ", group" : "")
            );
          })
        ),
        h("div", { className: "tui-line tui-t-muted", style: { marginTop: rows(1) } }, h("span", { className: "tui-help__key" }, "esc"), " close • ", h("span", { className: "tui-help__key" }, "⌫"), " back")
      )
    );
  }

  /* ------------------------------------------------------------------
   * Dev tools. gridLint finds what is off the 9 x 18 grid; GridLint draws
   * it. snapshot turns a mounted screen back into terminal text: plain,
   * ANSI (with kitty's OSC 66 for big text) or SVG.
   * ------------------------------------------------------------------ */
  var GRID_SIZES = { 12: 1, 15: 1, 16: 1, 30: 1, 45: 1, 60: 1, 75: 1, 90: 1, 105: 1 };

  function offGrid(v, step, tol) {
    var r = ((v % step) + step) % step;
    return Math.min(r, step - r) > tol;
  }

  function isHiddenEl(el, cs) {
    return cs.display === "none" || cs.visibility === "hidden" || el.classList.contains("tui-sr");
  }

  function painted(cs) {
    var bg = cs.backgroundColor;
    var hasBg = bg && bg !== "transparent" && !/rgba\([^)]*,\s*0\)$/.test(bg);
    var hasBorder = parseFloat(cs.borderTopWidth) > 0 || parseFloat(cs.borderLeftWidth) > 0;
    return hasBg || hasBorder || (cs.backgroundImage && cs.backgroundImage !== "none");
  }

  function moving(el, cs) {
    if (cs.transform && cs.transform !== "none") return true;
    return typeof el.getAnimations === "function" && el.getAnimations().some(function (a) { return a.playState === "running"; });
  }

  function gridLint(root, opts) {
    opts = opts || {};
    var tol = opts.tolerance == null ? 0.6 : opts.tolerance;
    root = root || document.body;
    var R = root.getBoundingClientRect();
    var issues = [];
    var seen = typeof WeakSet === "function" ? new WeakSet() : null;
    function add(el, rule, detail) {
      if (seen) { if (seen.has(el)) return; seen.add(el); }
      issues.push({ element: el, rule: rule, detail: detail });
    }
    var all = root.querySelectorAll("*");
    for (var i = 0; i < all.length; i++) {
      var el = all[i];
      if (el.closest(".tui-gridlint-ignore, .tui-gridlint__layer, svg, .tui-sr")) continue;
      var cs = getComputedStyle(el);
      if (isHiddenEl(el, cs) || moving(el, cs)) continue;
      var r = el.getBoundingClientRect();
      if (!r.width || !r.height) continue;
      // strokes sit at the centre of their cell on purpose
      var thin = r.width <= 4.5 || r.height <= 4.5;
      var x = r.left - R.left, y = r.top - R.top;
      if (!thin && cs.display !== "inline" && painted(cs) && el.getAttribute("aria-hidden") !== "true") {
        if (offGrid(x, CW, tol) || offGrid(y, CH, tol)) { add(el, "position", "at " + x.toFixed(1) + ", " + y.toFixed(1) + "px, not a whole cell"); continue; }
        if (offGrid(r.width, CW, tol) || offGrid(r.height, CH, tol)) { add(el, "size", r.width.toFixed(1) + " x " + r.height.toFixed(1) + "px, not whole cells"); continue; }
      }
      // text: allowed sizes, whole-row line heights, starts on a column
      var hasText = false;
      for (var c = el.firstChild; c; c = c.nextSibling) if (c.nodeType === 3 && /\S/.test(c.nodeValue)) { hasText = c; break; }
      if (!hasText) continue;
      var fs = Math.round(parseFloat(cs.fontSize));
      var inMobileInput = /^(INPUT|TEXTAREA)$/.test(el.tagName) && el.closest(".tui-mobile");
      if (!GRID_SIZES[fs] || (fs === 16 && !inMobileInput)) { add(el, "font-size", fs + "px is not a cell scale"); continue; }
      var lh = parseFloat(cs.lineHeight);
      if (!isNaN(lh) && cs.display !== "inline" && offGrid(lh, CH, tol)) { add(el, "line-height", lh + "px is not whole rows"); continue; }
      var rg = document.createRange();
      rg.setStart(hasText, hasText.nodeValue.search(/\S/));
      rg.setEnd(hasText, hasText.nodeValue.search(/\S/) + 1);
      var tr = rg.getClientRects()[0];
      if (tr && offGrid(tr.left - R.left, CW, tol)) add(el, "column", "text starts at " + (tr.left - R.left).toFixed(1) + "px");
    }
    return issues;
  }

  function GridLint(props) {
    var ref = useRef(null);
    var onState = useState(props.defaultOn !== false);
    var on = props.on != null ? props.on : onState[0];
    var found = useState([]);
    var tick = useState(0);
    useEffect(
      function () {
        if (!props.hotkey) return undefined;
        function onKey(e) { if (matchKey(e, props.hotkey)) { e.preventDefault(); onState[1](function (v) { return !v; }); } }
        document.addEventListener("keydown", onKey);
        return function () { document.removeEventListener("keydown", onKey); };
      },
      [props.hotkey]
    );
    useEffect(
      function () {
        if (!on || !ref.current) { found[1]([]); return undefined; }
        var t = null;
        function run() {
          clearTimeout(t);
          t = setTimeout(function () {
            var host = ref.current;
            if (!host) return;
            var R = host.getBoundingClientRect();
            var list = gridLint(host.querySelector(".tui-gridlint__content"), props);
            found[1](list.map(function (it) {
              var r = it.element.getBoundingClientRect();
              return { x: r.left - R.left, y: r.top - R.top, w: r.width, h: r.height, rule: it.rule, detail: it.detail };
            }));
            if (props.onReport) props.onReport(list);
          }, props.settle == null ? 600 : props.settle);
        }
        run();
        var mo = new MutationObserver(run);
        mo.observe(ref.current.querySelector(".tui-gridlint__content"), { subtree: true, childList: true, attributes: true, characterData: true });
        window.addEventListener("resize", run);
        return function () { clearTimeout(t); mo.disconnect(); window.removeEventListener("resize", run); };
      },
      [on, tick[0]]
    );
    var n = found[0].length;
    return h(
      "div",
      { ref: ref, className: cx("tui-gridlint", on && "tui-gridlint--on", props.className), style: props.style },
      h("div", { className: "tui-gridlint__content" }, props.children),
      on
        ? h(
            "div",
            { className: "tui-gridlint__layer", "aria-hidden": true },
            found[0].map(function (f, i) {
              return h("div", { key: i, className: "tui-gridlint__hit", style: { left: f.x + "px", top: f.y + "px", width: f.w + "px", height: f.h + "px" }, title: f.rule + ": " + f.detail });
            })
          )
        : null,
      props.badge === false
        ? null
        : h(
            "button",
            {
              type: "button",
              className: cx("tui-gridlint__badge", n ? "tui-gridlint__badge--off" : "tui-gridlint__badge--ok"),
              onClick: function () { if (props.on == null) onState[1](!on); tick[1](tick[0] + 1); },
              "aria-pressed": on
            },
            on ? (n ? "* grid: " + n + " off" : "✓ on grid") : "grid"
          )
    );
  }

  /* snapshot: the screen as a grid of cells. */
  var FRAMES = {
    normal: "┌┐└┘─│",
    rounded: "╭╮╰╯─│",
    thick: "┏┓┗┛━┃",
    double: "╔╗╚╝═║",
    block: "██████",
    "outer-half": "▛▜▙▟▀▄▌▐",
    "inner-half": "▗▖▝▘▄▀▐▌"
  };

  function parseRgb(s) {
    var m = /rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?\)/.exec(s || "");
    if (!m) return null;
    if (m[4] != null && parseFloat(m[4]) < 0.05) return null;
    return [Math.round(+m[1]), Math.round(+m[2]), Math.round(+m[3])];
  }

  function toHex(c) {
    return "#" + c.map(function (v) { return ("0" + v.toString(16)).slice(-2); }).join("");
  }

  function captureGrid(root) {
    var R = root.getBoundingClientRect();
    var W = Math.max(1, Math.round(R.width / CW)), H = Math.max(1, Math.round(R.height / CH));
    var cells = [];
    for (var i = 0; i < W * H; i++) cells.push({ ch: " " });
    function at(c, r) { return c >= 0 && r >= 0 && c < W && r < H ? cells[r * W + c] : null; }
    function box(r) {
      return {
        c0: Math.round((r.left - R.left) / CW), c1: Math.round((r.right - R.left) / CW),
        r0: Math.round((r.top - R.top) / CH), r1: Math.round((r.bottom - R.top) / CH)
      };
    }
    var rootBg = parseRgb(getComputedStyle(root).backgroundColor) || parseRgb(getComputedStyle(document.body).backgroundColor) || [0, 0, 0];
    var els = [root].concat(Array.prototype.slice.call(root.querySelectorAll("*")));
    var hidden = [];
    els.forEach(function (el) {
      if (el.closest("svg") && el.tagName.toLowerCase() !== "svg") return;
      if (hidden.some(function (p) { return p.contains(el); })) return;
      var cs = getComputedStyle(el);
      if (isHiddenEl(el, cs) || parseFloat(cs.opacity) === 0) { hidden.push(el); return; }
      var r = el.getBoundingClientRect();
      if (!r.width || !r.height) return;
      var b = box(r);
      var bg = parseRgb(cs.backgroundColor);
      if (!bg && /gradient/.test(cs.backgroundImage)) bg = parseRgb(cs.backgroundImage);
      if (bg) {
        if (r.width < 6 && r.height >= 9) {
          var cc = Math.floor((r.left + r.width / 2 - R.left) / CW);
          for (var y = b.r0; y < Math.max(b.r1, b.r0 + 1); y++) { var cv = at(cc, y); if (cv) { cv.ch = r.width >= 3 ? "┃" : "│"; cv.fg = bg; } }
        } else if (r.height < 6) {
          var rr = Math.floor((r.top + r.height / 2 - R.top) / CH);
          for (var x = b.c0; x < Math.max(b.c1, b.c0 + 1); x++) { var ch2 = at(x, rr); if (ch2) { ch2.ch = r.height >= 3 ? "━" : "─"; ch2.fg = bg; } }
        } else {
          for (var yy = b.r0; yy < b.r1; yy++) for (var xx = b.c0; xx < b.c1; xx++) { var c3 = at(xx, yy); if (c3) { c3.bg = bg; c3.ch = " "; c3.fg = null; } }
        }
      }
      if (el.classList.contains("tui-box__title") || el.classList.contains("tui-box__subtitle")) {
        for (var ty = b.r0; ty < Math.max(b.r1, b.r0 + 1); ty++) for (var tx = b.c0; tx < b.c1; tx++) { var tc = at(tx, ty); if (tc) { tc.ch = " "; tc.fg = null; } }
      }
      var variant = null;
      if (el.classList.contains("tui-box")) {
        Object.keys(FRAMES).forEach(function (k) { if (el.classList.contains("tui-box--" + k)) variant = k; });
      }
      if (variant) {
        var ps = getComputedStyle(el, "::before");
        var fc = parseRgb(ps.borderTopColor) || parseRgb(ps.backgroundColor) || parseRgb(cs.color);
        var fill = parseRgb(ps.backgroundColor);
        var f = FRAMES[variant];
        var top = b.r0, bot = b.r1 - 1, left = b.c0, right = b.c1 - 1;
        if (fill && variant.indexOf("half") === -1 && variant !== "block") for (var fy = top; fy <= bot; fy++) for (var fx = left; fx <= right; fx++) { var fcell = at(fx, fy); if (fcell) fcell.bg = fill; }
        var put = function (cx2, cy2, ch3) { var cell = at(cx2, cy2); if (cell) { cell.ch = ch3; cell.fg = fc; } };
        var hz = f.charAt(4), hzb = f.length > 6 ? f.charAt(5) : hz;
        var vt = f.length > 6 ? f.charAt(6) : f.charAt(5), vtr = f.length > 6 ? f.charAt(7) : vt;
        for (var bx = left + 1; bx < right; bx++) { put(bx, top, hz); put(bx, bot, hzb); }
        for (var by = top + 1; by < bot; by++) { put(left, by, vt); put(right, by, vtr); }
        put(left, top, f.charAt(0)); put(right, top, f.charAt(1)); put(left, bot, f.charAt(2)); put(right, bot, f.charAt(3));
      }
      if (el.classList.contains("tui-rule--horizontal")) {
        var rs = getComputedStyle(el, "::before");
        var rc = parseRgb(rs.backgroundColor) || parseRgb(rs.borderTopColor) || parseRgb(cs.color);
        var rch = el.classList.contains("tui-rule--heavy") ? "━" : el.classList.contains("tui-rule--double") ? "═" : "─";
        for (var rx = b.c0; rx < b.c1; rx++) { var rcell = at(rx, b.r0); if (rcell) { rcell.ch = rch; rcell.fg = rc; } }
      }
    });
    var walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, null);
    var node;
    var rg = document.createRange();
    while ((node = walker.nextNode())) {
      var p = node.parentElement;
      if (!p || hidden.some(function (hh) { return hh.contains(p); }) || p.closest(".tui-sr, svg, style, script")) continue;
      var pcs = getComputedStyle(p);
      if (pcs.visibility === "hidden" || parseFloat(pcs.opacity) === 0) continue;
      var fg = parseRgb(pcs.color);
      var fsz = parseFloat(pcs.fontSize);
      var s = Math.max(1, Math.round(fsz / 15));
      var bold = parseInt(pcs.fontWeight, 10) >= 600;
      var ital = pcs.fontStyle === "italic";
      var und = /underline/.test(pcs.textDecorationLine);
      var text = node.nodeValue;
      var lastCol = -1, lastRow = -1;
      for (var ci = 0; ci < text.length; ci++) {
        var chr = text.charAt(ci);
        var code = text.charCodeAt(ci);
        if (code >= 0xd800 && code <= 0xdbff) { chr = text.slice(ci, ci + 2); }
        rg.setStart(node, ci);
        rg.setEnd(node, ci + chr.length);
        if (chr.length === 2) ci++;
        var tr = rg.getBoundingClientRect();
        if (!tr.width && !tr.height) continue;
        var col = Math.round((tr.left - R.left) / CW);
        var row = Math.round((tr.top + tr.height / 2 - s * CH / 2 - R.top) / CH);
        if (row === lastRow && col <= lastCol) col = lastCol + 1;
        lastCol = col + s - 1;
        lastRow = row;
        if (/\s/.test(chr)) continue;
        var cell = at(col, row);
        if (!cell) continue;
        cell.ch = chr; cell.fg = fg; cell.bold = bold; cell.italic = ital; cell.underline = und; cell.scale = s;
        for (var dy = 0; dy < s; dy++) for (var dx = 0; dx < s; dx++) if (dx || dy) { var cc2 = at(col + dx, row + dy); if (cc2) { cc2.ch = ""; cc2.cont = true; } }
      }
    }
    return { width: W, height: H, cells: cells, background: rootBg };
  }

  function escXml(s) {
    return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
  }

  function snapshot(root, opts) {
    opts = opts || {};
    var fmt = opts.format || "text";
    var g = captureGrid(root);
    var W = g.width, H = g.height, cells = g.cells;
    var r, c, cell;
    if (fmt === "grid") return g;
    if (fmt === "text") {
      var lines = [];
      for (r = 0; r < H; r++) {
        var s = "";
        for (c = 0; c < W; c++) { cell = cells[r * W + c]; s += cell.cont ? (cell.ch || " ") : cell.ch; }
        lines.push(s.replace(/\s+$/, ""));
      }
      while (lines.length && !lines[lines.length - 1]) lines.pop();
      return lines.join("\n");
    }
    if (fmt === "ansi") {
      var out = [];
      for (r = 0; r < H; r++) {
        var line = "", cur = "", skip = 0;
        for (c = 0; c < W; c++) {
          cell = cells[r * W + c];
          if (skip > 0) { skip--; continue; }
          if (cell.cont) { line += "\x1b[1C"; continue; }
          if (cell.scale > 1) skip = cell.scale - 1;
          var sgr = [];
          if (cell.bold) sgr.push(1);
          if (cell.italic) sgr.push(3);
          if (cell.underline) sgr.push(4);
          if (cell.fg) sgr.push("38;2;" + cell.fg.join(";"));
          if (cell.bg) sgr.push("48;2;" + cell.bg.join(";"));
          var key = sgr.join(";");
          if (key !== cur) { line += "\x1b[0" + (key ? ";" + key : "") + "m"; cur = key; }
          line += cell.scale > 1 ? "\x1b]66;s=" + cell.scale + ";" + cell.ch + "\x07" : cell.ch;
        }
        out.push(line + "\x1b[0m");
      }
      return out.join("\n") + "\n";
    }
    // svg
    var bgHex = toHex(g.background);
    var parts = ['<svg xmlns="http://www.w3.org/2000/svg" width="' + W * CW + '" height="' + H * CH + '" viewBox="0 0 ' + W * CW + " " + H * CH + '">'];
    parts.push('<style>text{font-family:"JetBrains Mono",ui-monospace,monospace;font-variant-ligatures:none;white-space:pre}</style>');
    parts.push('<rect width="100%" height="100%" fill="' + bgHex + '"/>');
    for (r = 0; r < H; r++) {
      c = 0;
      while (c < W) {
        cell = cells[r * W + c];
        if (!cell.bg) { c++; continue; }
        var start = c, hex = toHex(cell.bg);
        while (c < W && cells[r * W + c].bg && toHex(cells[r * W + c].bg) === hex) c++;
        parts.push('<rect x="' + start * CW + '" y="' + r * CH + '" width="' + (c - start) * CW + '" height="' + CH + '" fill="' + hex + '"/>');
      }
    }
    for (r = 0; r < H; r++) {
      c = 0;
      while (c < W) {
        cell = cells[r * W + c];
        if (!cell.ch || cell.ch === " " || cell.cont) { c++; continue; }
        var sc = cell.scale || 1;
        var style = (cell.fg ? toHex(cell.fg) : "#ffffff") + (cell.bold ? "b" : "") + (cell.italic ? "i" : "") + (cell.underline ? "u" : "") + sc;
        var xs = [], chars = "";
        while (c < W) {
          var cc = cells[r * W + c];
          var st2 = (cc.fg ? toHex(cc.fg) : "#ffffff") + (cc.bold ? "b" : "") + (cc.italic ? "i" : "") + (cc.underline ? "u" : "") + (cc.scale || 1);
          if (!cc.ch || cc.ch === " " || cc.cont || st2 !== style) break;
          xs.push(c * CW);
          chars += cc.ch;
          c += sc;
        }
        parts.push(
          '<text x="' + xs.join(" ") + '" y="' + (r * CH + 14.4 * sc).toFixed(1) + '" font-size="' + 15 * sc + '" fill="' + (cell.fg ? toHex(cell.fg) : "#ffffff") + '"' +
            (cell.bold ? ' font-weight="700"' : "") + (cell.italic ? ' font-style="italic"' : "") + (cell.underline ? ' text-decoration="underline"' : "") + ">" + escXml(chars) + "</text>"
        );
      }
    }
    parts.push("</svg>");
    return parts.join("\n");
  }

  window.TUI = {
    Screen: Screen,
    Text: Text,
    Typewriter: Typewriter,
    Box: Box,
    Dialog: Dialog,
    Desktop: Desktop,
    Window: Window,
    Badge: Badge,
    Button: Button,
    Field: Field,
    TextInput: TextInput,
    TextArea: TextArea,
    Select: Select,
    MultiSelect: MultiSelect,
    List: List,
    Table: Table,
    Tree: Tree,
    Tabs: Tabs,
    Spinner: Spinner,
    Progress: Progress,
    Paginator: Paginator,
    Help: Help,
    StatusBar: StatusBar,
    Checkbox: Checkbox,
    RadioGroup: RadioGroup,
    Switch: Switch,
    ComboBox: ComboBox,
    SpinBox: SpinBox,
    Slider: Slider,
    MenuBar: MenuBar,
    Menu: Menu,
    ContextMenu: ContextMenu,
    Toolbar: Toolbar,
    Splitter: Splitter,
    ScrollArea: ScrollArea,
    Tooltip: Tooltip,
    TreeView: TreeView,
    Calendar: Calendar,
    DateEdit: DateEdit,
    Rule: Rule,
    TabView: TabView,
    ColorPicker: ColorPicker,
    ColorDialog: ColorDialog,
    FileDialog: FileDialog,
    DockArea: DockArea,
    MobileScreen: MobileScreen,
    AppBar: AppBar,
    TabBar: TabBar,
    Cell: Cell,
    CellGroup: CellGroup,
    SegmentedControl: SegmentedControl,
    Sheet: Sheet,
    ActionSheet: ActionSheet,
    Toast: Toast,
    MotionScope: MotionScope,
    Motion: Motion,
    Presence: Presence,
    Stagger: Stagger,
    Swap: Swap,
    ScreenStack: ScreenStack,
    Skeleton: Skeleton,
    EmptyState: EmptyState,
    Picker: Picker,
    Chooser: Chooser,
    Icon: Icon,
    Kbd: Kbd,
    Sparkline: Sparkline,
    BarChart: BarChart,
    LineChart: LineChart,
    Heatmap: Heatmap,
    Gauge: Gauge,
    Stat: Stat,
    CodeBlock: CodeBlock,
    Diff: Diff,
    Log: Log,
    Traceback: Traceback,
    Markdown: Markdown,
    BlockText: BlockText,
    CommandPalette: CommandPalette,
    WhichKey: WhichKey,
    GridLint: GridLint,
    icons: ICONS,
    iconChar: iconChar,
    fileIcon: fileIcon,
    highlight: highlightCode,
    fuzzyMatch: fuzzyMatch,
    gridLint: gridLint,
    snapshot: snapshot,
    createMemoryFS: createMemoryFS,
    cell: { width: CW, height: CH }
  };
})();
