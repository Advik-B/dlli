import type * as React from 'react';

/** A colour token name (for example 'accent', 'highlight', 'ansi-blue') or a raw CSS colour. */
export type ColorRef = string;

export type Tone = 'fg' | 'muted' | 'faint' | 'accent' | 'highlight' | 'highlight-dim' | 'success' | 'warning' | 'error' | 'info' | 'border';

export interface ScreenProps {
  /** Content width in columns (9px each). Padding is added on top. */
  cols?: number;
  /** Minimum content height in rows (18px each). */
  rows?: number;
  /** Padding as [rows, cols]. Default [1, 2]. */
  pad?: [number, number];
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Screen(props: ScreenProps): React.ReactElement;

export interface TextProps {
  tone?: Tone;
  /** A token name or CSS colour; overrides tone. */
  color?: ColorRef;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  /** Render as a one-row block line instead of an inline span. */
  block?: boolean;
  /**
   * Size in whole cells, after kitty's text sizing protocol. 2-7: each character fills an
   * n x n block of cells (2 is 30px on 36px). 'fine': 12px inside one row, the run rounded
   * up to whole columns. Default 1 (body).
   */
  size?: 'fine' | 1 | 2 | 3 | 4 | 5 | 6 | 7;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Text(props: TextProps): React.ReactElement;

export interface BoxProps {
  /** Lip Gloss border style. Default 'normal'. */
  variant?: 'normal' | 'rounded' | 'thick' | 'double' | 'block' | 'outer-half' | 'inner-half' | 'hidden';
  /** Frame colour. Default the `border` token. */
  color?: ColorRef;
  /** Fill behind the content and the title. */
  fill?: ColorRef;
  /** Text set into the top border, two columns from the left corner. */
  title?: React.ReactNode;
  titleColor?: ColorRef;
  /** Text set into the bottom border, two columns from the right corner. */
  subtitle?: React.ReactNode;
  subtitleColor?: ColorRef;
  /** Horizontal padding in columns inside the frame. Default 1. */
  padX?: number;
  /** Vertical padding in rows inside the frame. Default 0. */
  padY?: number;
  /** Outer width in columns, frame included. */
  cols?: number;
  /** Minimum outer height in rows, frame included. */
  rows?: number;
  /** Set a side to false to leave it open. */
  sides?: { top?: boolean; right?: boolean; bottom?: boolean; left?: boolean };
  /** Stretch to the container width instead of shrinking to content. */
  block?: boolean;
  /** Draw the frame in, then fade the content in. */
  reveal?: boolean;
  /** Delay before the reveal starts, in ms. */
  revealDelay?: number;
  /** Add the one-cell hard shadow (shadow-overlay). For floating panels only. */
  elevated?: boolean;
  role?: string;
  'aria-label'?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Box(props: BoxProps): React.ReactElement;

export interface TypewriterProps {
  text: string;
  /** 'type' reveals characters; 'scramble' resolves them out of noise. Default 'type'. */
  mode?: 'type' | 'scramble';
  /** Milliseconds per character. Default 28 (duration-type). */
  speed?: number;
  /** Milliseconds before typing starts. */
  delay?: number;
  /** Block cursor after the text. true (default), false, or 'while-typing'. */
  cursor?: boolean | 'while-typing';
  tone?: Tone;
  bold?: boolean;
  block?: boolean;
  /** Show the full text at once. Reduced motion does the same. */
  still?: boolean;
  onDone?: () => void;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Typewriter(props: TypewriterProps): React.ReactElement;

export interface DialogProps {
  title?: React.ReactNode;
  /** Default true. Setting false plays the exit and then unmounts. */
  open?: boolean;
  onClose?: () => void;
  /** Usually two Buttons, affirmative first. */
  actions?: React.ReactNode;
  /** Outer width of the panel in columns. */
  cols?: number;
  variant?: BoxProps['variant'];
  color?: ColorRef;
  /** Position inside the nearest positioned parent instead of the viewport. */
  inline?: boolean;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Dialog(props: DialogProps): React.ReactElement | null;

export interface DesktopProps {
  /** Width in columns. Default: fill the parent. */
  cols?: number;
  /** Height in rows. Default: fill the parent. */
  rows?: number;
  /** false removes the dot grid. */
  pattern?: boolean;
  /** Id of the window in front at first. */
  defaultFocus?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Desktop(props: DesktopProps): React.ReactElement;

export interface WindowProps {
  /** Stable id; needed for focus order when windows are reordered. */
  id?: string;
  title?: React.ReactNode;
  /** Position in cells from the Desktop's top-left. */
  x?: number;
  y?: number;
  /** Outer size in cells, frame included. Default 30 x 10. */
  cols?: number;
  rows?: number;
  /** Smallest size the grip allows. Default 16 x 4. */
  minCols?: number;
  minRows?: number;
  /** Controlled collapse; leave out to let the window keep its own. */
  collapsed?: boolean;
  defaultCollapsed?: boolean;
  /** true brings the window to the front. */
  focused?: boolean;
  /** Default true. */
  collapsible?: boolean;
  /** Default true. */
  resizable?: boolean;
  /** Default true. */
  draggable?: boolean;
  /** Shows × in the title bar. */
  closable?: boolean;
  onClose?: () => void;
  /** Called after a move settles, in cells. */
  onMove?: (x: number, y: number) => void;
  /** Called after a resize settles, in cells. */
  onResize?: (cols: number, rows: number) => void;
  onCollapse?: (collapsed: boolean) => void;
  /** Starting stacking order. */
  z?: number;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Window(props: WindowProps): React.ReactElement | null;

export interface BadgeProps {
  tone?: 'badge' | 'highlight' | 'selection' | 'muted';
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Badge(props: BadgeProps): React.ReactElement;

export interface ButtonProps {
  /** Draw as the focused button (highlight fill). Keyboard focus does the same. */
  focused?: boolean;
  onClick?: React.MouseEventHandler<HTMLButtonElement>;
  onFocus?: React.FocusEventHandler<HTMLButtonElement>;
  onMouseEnter?: React.MouseEventHandler<HTMLButtonElement>;
  disabled?: boolean;
  type?: 'button' | 'submit' | 'reset';
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Button(props: ButtonProps): React.ReactElement;

export interface FieldProps {
  title?: React.ReactNode;
  description?: React.ReactNode;
  /** Shows the heavy focus rail in the first column. */
  focused?: boolean;
  /** true adds " *" to the title; a string also prints "* message" under the control. */
  error?: boolean | string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Field(props: FieldProps): React.ReactElement;

export interface TextInputProps {
  value?: string;
  placeholder?: string;
  /** Default "> ". Pass "" for none. */
  prompt?: string;
  /** Static display only: draws the block cursor after the value. */
  focused?: boolean;
  /** Width of the value area in columns. Default 20. */
  cols?: number;
  /** When given, renders a real <input>; the browser caret is used instead of the drawn cursor. */
  onChange?: (value: string, event: React.ChangeEvent<HTMLInputElement>) => void;
  autoFocus?: boolean;
  /** Accessible name when no visible label is present. */
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
export declare function TextInput(props: TextInputProps): React.ReactElement;

export interface TextAreaProps {
  value?: string;
  /** Visible rows. Default the number of lines. */
  rows?: number;
  /** Width in columns of the text area, gutter excluded. Default 40. */
  cols?: number;
  /** Default true. */
  lineNumbers?: boolean;
  /** Index of the line holding the cursor. Default the last line. */
  cursorLine?: number;
  focused?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function TextArea(props: TextAreaProps): React.ReactElement;

export interface Option<V = string> {
  label: React.ReactNode;
  value: V;
}

export interface SelectProps<V = string> {
  options: Option<V>[];
  value?: V;
  /** Row of the "> " selector. Pass it to control the cursor; leave it out and the component keeps its own. */
  cursor?: number;
  /** false hides the selector. */
  focused?: boolean;
  onChange?: (value: V) => void;
  /** Called when the cursor moves by keyboard or pointer. */
  onCursor?: (index: number) => void;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Select<V = string>(props: SelectProps<V>): React.ReactElement;

export interface MultiSelectProps<V = string> {
  options: Option<V>[];
  value?: V[];
  /** Row of the "> " selector. Pass it to control the cursor; leave it out and the component keeps its own. */
  cursor?: number;
  focused?: boolean;
  onChange?: (value: V[]) => void;
  onCursor?: (index: number) => void;
  className?: string;
  style?: React.CSSProperties;
}
export declare function MultiSelect<V = string>(props: MultiSelectProps<V>): React.ReactElement;

export interface ListItem {
  key?: string;
  title: React.ReactNode;
  description?: React.ReactNode;
}

export interface ListProps {
  title?: React.ReactNode;
  items: ListItem[];
  /** Index of the selected item. Pass it to control the selection. */
  selected?: number;
  /** Starting selection when uncontrolled. Default 0. */
  defaultSelected?: number;
  /** Enter or Space on the selected item. */
  onActivate?: (index: number) => void;
  /** Status line under the title. Default "<n> items"; false hides it. */
  status?: React.ReactNode | false;
  /** Word used in the default status line. Default "items". */
  noun?: string;
  /** Total pages: shows a dot paginator under the items. */
  pages?: number;
  page?: number;
  help?: HelpBinding[];
  /** Passed to the List's Help line, e.g. { auto: true } or { defaultShown: false }. */
  helpProps?: Omit<HelpProps, 'bindings'>;
  onSelect?: (index: number) => void;
  /** Width in columns. */
  cols?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function List(props: ListProps): React.ReactElement;

export interface TableColumn {
  title: string;
  /** Content width in columns, padding excluded. Default 10. */
  width?: number;
  align?: 'left' | 'right' | 'center';
}

export interface TableProps {
  columns: TableColumn[];
  rows: Array<Array<string | number>>;
  /** 'plain' is the Bubbles table (header rule, selectable rows); 'grid' is the Lip Gloss table (full frame). */
  variant?: 'plain' | 'grid';
  /** Row drawn with selection colours ('plain' only). Passing it makes the table selectable. */
  selected?: number;
  /** Let the table keep its own selection ('plain' only). */
  selectable?: boolean;
  defaultSelected?: number;
  onSelect?: (index: number) => void;
  onActivate?: (index: number) => void;
  /** Move the selection with the pointer. */
  hoverSelect?: boolean;
  /** Rule colour. Default `border` for plain, `accent` for grid. */
  color?: ColorRef;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Table(props: TableProps): React.ReactElement;

export interface TreeNode {
  label: React.ReactNode;
  tone?: Tone;
  children?: Array<TreeNode | string>;
}

export interface TreeProps {
  root: TreeNode;
  /** 'rounded' ends branches with ╰──, 'default' with └──. */
  enumerator?: 'rounded' | 'default';
  /** Slide the lines in one by one. */
  reveal?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Tree(props: TreeProps): React.ReactElement;

export interface TabsProps {
  tabs: React.ReactNode[];
  /** Pass it to control the active tab. */
  active?: number;
  /** Starting tab when uncontrolled. Default 0. */
  defaultActive?: number;
  onChange?: (index: number) => void;
  /** Width of the baseline in columns. Default 60. */
  cols?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Tabs(props: TabsProps): React.ReactElement;

export interface SpinnerProps {
  kind?: 'dot' | 'line' | 'minidot' | 'jump' | 'pulse' | 'points' | 'meter' | 'ellipsis';
  label?: React.ReactNode;
  tone?: Tone;
  /** Hold one frame (for screenshots and reduced motion). */
  still?: boolean;
  frame?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Spinner(props: SpinnerProps): React.ReactElement;

export interface ProgressProps {
  /** 0 to 1. Ignored when indeterminate. */
  value?: number;
  /** Bar width in columns. Default 40. */
  cols?: number;
  /** Default true. */
  showPercent?: boolean;
  /** Fill in half-cell steps, as Bubbles does, instead of gliding. */
  stepped?: boolean;
  /** Unknown length: a blended segment sweeps the track. */
  indeterminate?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Progress(props: ProgressProps): React.ReactElement;

export interface PaginatorProps {
  total: number;
  /** Zero-based. */
  page?: number;
  type?: 'dots' | 'arabic';
  className?: string;
}
export declare function Paginator(props: PaginatorProps): React.ReactElement;

export interface HelpBinding {
  key: string;
  desc: string;
}

export interface HelpProps {
  bindings: HelpBinding[];
  /** Default " • ". */
  separator?: string;
  /** Controlled visibility. Leave it out to let the line keep its own state. */
  shown?: boolean;
  /** Starting visibility when nothing is stored. Default true. */
  defaultShown?: boolean;
  /** Called with the new visibility after a toggle. */
  onToggle?: (shown: boolean) => void;
  /** Key that toggles the line anywhere on the page, except while typing. Default "?". */
  toggleKey?: string;
  /** false removes the toggle key, the "? hide" item and the hint: the line is always shown. */
  toggle?: boolean;
  /** false hides the "? keys" hint while the line is hidden (the key still works). */
  hint?: boolean;
  /** Hide after the first mouse click; show again on a navigation key. Not stored. */
  auto?: boolean;
  /** Remember the choice in this browser. Default true. */
  persist?: boolean;
  /** localStorage key for the remembered choice. Default "tui-help". */
  storageKey?: string;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Help(props: HelpProps): React.ReactElement;

export interface StatusBarItem {
  label: React.ReactNode;
  tone?: 'selection' | 'badge' | 'accent';
}

export interface StatusBarProps {
  /** Highlighted segment on the left, such as a mode name. */
  mode?: React.ReactNode;
  text?: React.ReactNode;
  /** Filled segments on the right. */
  items?: StatusBarItem[];
  /** Width in columns. */
  cols?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function StatusBar(props: StatusBarProps): React.ReactElement;

export interface CheckboxProps {
  label?: React.ReactNode;
  /** true, false or 'mixed'. Leave out for uncontrolled. */
  checked?: boolean | 'mixed';
  defaultChecked?: boolean | 'mixed';
  onChange?: (checked: boolean) => void;
  disabled?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Checkbox(props: CheckboxProps): React.ReactElement;

export interface RadioGroupProps<V = string> {
  options: Array<{ label: React.ReactNode; value: V; disabled?: boolean }>;
  value?: V;
  defaultValue?: V;
  onChange?: (value: V) => void;
  /** Default 'vertical'. */
  orientation?: 'vertical' | 'horizontal';
  /** Accessible name for the group. */
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
export declare function RadioGroup<V = string>(props: RadioGroupProps<V>): React.ReactElement;

export interface SwitchProps {
  label?: React.ReactNode;
  checked?: boolean;
  defaultChecked?: boolean;
  onChange?: (checked: boolean) => void;
  disabled?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Switch(props: SwitchProps): React.ReactElement;

export interface ComboBoxProps<V = string> {
  /** `icon` and `description` show in the mobile sheet list only. */
  options: Array<{ label: React.ReactNode; value: V; disabled?: boolean; icon?: string; description?: React.ReactNode }>;
  value?: V;
  defaultValue?: V;
  onChange?: (value: V) => void;
  /** Width of the closed control in columns. Default 20. */
  cols?: number;
  placeholder?: string;
  /** Accessible name when there is no visible label. */
  label?: string;
  disabled?: boolean;
  /** Start with the list open. */
  defaultOpen?: boolean;
  /** In a MobileScreen: a sheet list of Cells (default) or a wheel Picker with Done. */
  mobile?: 'list' | 'wheel';
  className?: string;
  style?: React.CSSProperties;
}
export declare function ComboBox<V = string>(props: ComboBoxProps<V>): React.ReactElement;

export interface SpinBoxProps {
  value?: number;
  defaultValue?: number;
  onChange?: (value: number) => void;
  min?: number;
  max?: number;
  /** Default 1. Its decimals set the display precision unless decimals is given. */
  step?: number;
  decimals?: number;
  /** Width of the number in columns. Default 6. */
  cols?: number;
  prefix?: string;
  suffix?: string;
  label?: string;
  disabled?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function SpinBox(props: SpinBoxProps): React.ReactElement;

export interface SliderProps {
  value?: number;
  defaultValue?: number;
  onChange?: (value: number) => void;
  /** Default 0. */
  min?: number;
  /** Default 100. */
  max?: number;
  /** Default 1. */
  step?: number;
  /** Track width in columns. Default 30. */
  cols?: number;
  suffix?: string;
  /** Default true. */
  showValue?: boolean;
  /** Width of the value readout in columns. */
  valueCols?: number;
  label?: string;
  disabled?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Slider(props: SliderProps): React.ReactElement;

export interface MenuItem {
  label?: React.ReactNode;
  /** Shown right-aligned, e.g. 'ctrl+s'. */
  shortcut?: string;
  disabled?: boolean;
  /** true or false adds a check column to the menu. */
  checked?: boolean;
  /** One level of submenu. */
  submenu?: MenuItem[];
  /** Draws a rule instead of an item. */
  separator?: boolean;
  onSelect?: (item: MenuItem) => void;
  key?: string;
  [extra: string]: unknown;
}

export interface MenuProps {
  items: MenuItem[];
  onAction?: (item: MenuItem) => void;
  onClose?: () => void;
  /** Width in columns. Default: fits the content. */
  cols?: number;
  /** Default true: the menu takes focus when shown. */
  autoFocus?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Menu(props: MenuProps): React.ReactElement;

export interface MenuBarProps {
  /** Put & before the mnemonic letter: '&File'. */
  menus: Array<{ label: string; items: MenuItem[] }>;
  onAction?: (item: MenuItem) => void;
  /** Text at the right end of the bar. */
  right?: React.ReactNode;
  cols?: number;
  /** Index of a menu to show open at first. */
  defaultOpen?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function MenuBar(props: MenuBarProps): React.ReactElement;

export interface ContextMenuProps {
  items: MenuItem[];
  onAction?: (item: MenuItem) => void;
  /** [col, row] to show the menu open at first. */
  defaultPosition?: [number, number];
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function ContextMenu(props: ContextMenuProps): React.ReactElement;

export interface ToolbarItem {
  /** One character from the font. */
  icon?: string;
  label?: string;
  onClick?: React.MouseEventHandler<HTMLButtonElement>;
  /** A toggle tool; true draws it pressed. */
  checked?: boolean;
  disabled?: boolean;
  tone?: 'success' | 'error';
  tooltip?: string;
  separator?: boolean;
  key?: string;
}

export interface ToolbarProps {
  items: ToolbarItem[];
  /** false shows icons only. Default true. */
  showLabels?: boolean;
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Toolbar(props: ToolbarProps): React.ReactElement;

export interface SplitterProps {
  /** 'horizontal' puts the panes side by side. Default 'horizontal'. */
  orientation?: 'horizontal' | 'vertical';
  /** Size of the first pane in columns (horizontal) or rows (vertical). */
  size?: number;
  defaultSize?: number;
  onChange?: (size: number) => void;
  /** Smallest first pane. Default 4. */
  min?: number;
  /** Smallest second pane. Default min. */
  minAfter?: number;
  cols?: number;
  rows?: number;
  className?: string;
  style?: React.CSSProperties;
  /** Exactly two panes. */
  children?: React.ReactNode;
}
export declare function Splitter(props: SplitterProps): React.ReactElement;

export interface ScrollAreaProps {
  cols?: number;
  rows?: number;
  label?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function ScrollArea(props: ScrollAreaProps): React.ReactElement;

export interface TooltipProps {
  text: React.ReactNode;
  /** Milliseconds before it appears. Default 450. */
  delay?: number;
  placement?: 'bottom' | 'top';
  /** Force it visible. */
  open?: boolean;
  className?: string;
  /** Exactly one element: the target. */
  children: React.ReactElement;
}
export declare function Tooltip(props: TooltipProps): React.ReactElement;

export interface TreeViewNode {
  label: React.ReactNode;
  id?: string;
  tone?: Tone;
  /** Open at first. */
  expanded?: boolean;
  children?: Array<TreeViewNode | string>;
}

export interface TreeViewProps {
  root: TreeViewNode;
  /** Levels open at first. Default 1. */
  expandDepth?: number;
  /** Id of the selected node (a node's id, or its path like "0/1/0"). */
  selected?: string;
  onSelect?: (id: string, node: TreeViewNode) => void;
  onToggle?: (id: string, open: boolean) => void;
  onActivate?: (id: string, node: TreeViewNode) => void;
  enumerator?: 'rounded' | 'default';
  cols?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function TreeView(props: TreeViewProps): React.ReactElement;

export interface CalendarProps {
  /** YYYY-MM-DD. */
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  onActivate?: (value: string) => void;
  /** YYYY-MM-DD. Default: the real date. */
  today?: string;
  /** 1 = Monday (default), 0 = Sunday. */
  weekStart?: number;
  /** Arrow keys also choose the day. Default true. */
  selectOnMove?: boolean;
  autoFocus?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Calendar(props: CalendarProps): React.ReactElement;

export interface DateEditProps {
  value?: string;
  defaultValue?: string;
  onChange?: (value: string) => void;
  placeholder?: string;
  today?: string;
  weekStart?: number;
  label?: string;
  /** Years in the mobile wheel. Default: 100 years back to 20 ahead of today. */
  yearRange?: [number, number];
  defaultOpen?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function DateEdit(props: DateEditProps): React.ReactElement;

export interface RuleProps {
  variant?: 'light' | 'heavy' | 'double' | 'dashed';
  orientation?: 'horizontal' | 'vertical';
  title?: React.ReactNode;
  align?: 'left' | 'center';
  color?: ColorRef;
  cols?: number;
  rows?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Rule(props: RuleProps): React.ReactElement;

export interface TabViewProps {
  tabs: Array<{ label: React.ReactNode; content: React.ReactNode }>;
  active?: number;
  defaultActive?: number;
  onChange?: (index: number) => void;
  cols?: number;
  /** Minimum page height in rows. */
  rows?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function TabView(props: TabViewProps): React.ReactElement;

export interface ColorPickerProps {
  /** '#rrggbb'. Leave out for uncontrolled. */
  value?: string;
  /** Default '#7571f9'. */
  defaultValue?: string;
  /** Called with '#rrggbb'. */
  onChange?: (value: string) => void;
  /** The colour being replaced, shown as "old" beside the new one. */
  original?: string;
  /** Token names or CSS colours. Default the 16 ansi-* tokens; [] hides the row. */
  swatches?: ColorRef[];
  /** Width of the saturation/brightness field in columns. Default 24. */
  cols?: number;
  /** Height of the field in rows. Default 8. */
  rows?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function ColorPicker(props: ColorPickerProps): React.ReactElement;

export interface ColorDialogProps {
  /** Starting colour, '#rrggbb', also shown as "old". Default '#7571f9'. */
  value?: string;
  /** OK, with the chosen '#rrggbb'. The dialog stays open until `open` is false. */
  onAccept?: (value: string) => void;
  /** Cancel, a click on the scrim, or Escape (not inline). */
  onCancel?: () => void;
  /** Default true. */
  open?: boolean;
  /** Position inside the nearest positioned parent instead of the viewport. */
  inline?: boolean;
  /** Default 'Select colour'. */
  title?: React.ReactNode;
  swatches?: ColorRef[];
}
export declare function ColorDialog(props: ColorDialogProps): React.ReactElement | null;

export interface FileEntry {
  name: string;
  type: 'file' | 'dir';
  /** Bytes. Ignored for folders. */
  size?: number | null;
  /** Shown as given, e.g. '2026-12-03'. */
  modified?: string;
}

/** Anything that lists a folder. */
export interface FileSystem {
  list(path: string): FileEntry[] | Promise<FileEntry[]>;
}

export interface MemoryFile {
  __file: true;
  size?: number;
  modified?: string;
}

/** A folder: names to files or folders. `__modified` is the folder's own date. */
export interface MemoryDir {
  __modified?: string;
  [name: string]: MemoryDir | MemoryFile | string | undefined;
}

/** Builds a FileSystem from a nested object, for previews and tests. */
export declare function createMemoryFS(tree: MemoryDir): FileSystem;

export interface FileFilter {
  label: string;
  /** Globs: '*', '*.go', 'go.mod'. Case-insensitive. */
  patterns: string[];
}

export interface FileDialogProps {
  fs: FileSystem;
  /** Default 'open'. */
  mode?: 'open' | 'openMultiple' | 'save' | 'directory';
  /** Default '/'. */
  home?: string;
  /** Folder shown first. Default home. */
  defaultPath?: string;
  /** Default [{ label: 'Home', path: home }]. */
  places?: Array<{ label: string; path: string }>;
  /** Default [{ label: 'All files', patterns: ['*'] }]. */
  filters?: FileFilter[];
  /** Starting file name in save mode. */
  defaultName?: string;
  /** Show names starting with '.'. Default false. */
  showHidden?: boolean;
  /** Default 'Open', 'Save' or 'Choose' by mode. */
  acceptLabel?: string;
  /** Default 'Open', 'Save as' or 'Choose folder' by mode. */
  title?: React.ReactNode;
  /** A path; an array of paths in 'openMultiple'. The dialog stays open until `open` is false. */
  onAccept?: (path: string | string[]) => void;
  onCancel?: () => void;
  onNavigate?: (path: string) => void;
  /** Default true. */
  open?: boolean;
  inline?: boolean;
  /** Render the body without its Dialog. */
  embedded?: boolean;
  /** Outer width of the panel in columns. Default 72. */
  cols?: number;
  /** Height of the file list in rows. Default 10. */
  rows?: number;
}
export declare function FileDialog(props: FileDialogProps): React.ReactElement | null;

export type DockSide = 'left' | 'right' | 'bottom' | 'center';

export interface DockPanel {
  id: string;
  title: string;
  content?: React.ReactNode;
  /** Default true. */
  closable?: boolean;
  /** Size when floated, in cells. Default 34 x 10. */
  floatCols?: number;
  floatRows?: number;
}

export interface DockRegionLayout {
  /** Panel ids, in tab order. */
  panels: string[];
  /** Id of the shown tab. Default the first. */
  active?: string | null;
  /** Columns for left and right (default 26, 30), rows for bottom (default 8). */
  size?: number;
}

export interface DockLayout {
  left?: DockRegionLayout;
  right?: DockRegionLayout;
  bottom?: DockRegionLayout;
  center?: DockRegionLayout;
  /** Floating panels, position and size in cells. */
  floating?: Array<{ id: string; x: number; y: number; cols: number; rows: number }>;
}

export interface DockAreaProps {
  panels: DockPanel[];
  /** Controlled layout. */
  layout?: DockLayout;
  /** Starting layout when uncontrolled. Default: every panel a tab in center. */
  defaultLayout?: DockLayout;
  onLayoutChange?: (layout: DockLayout) => void;
  /** Called after a panel is closed. */
  onClose?: (id: string) => void;
  /** Shown in an empty center. Default 'Drop a panel here'. */
  emptyText?: React.ReactNode;
  cols?: number;
  rows?: number;
  className?: string;
  style?: React.CSSProperties;
}
export declare function DockArea(props: DockAreaProps): React.ReactElement;

export interface MobileScreenProps {
  /** Usually an AppBar. Pads by the top safe area. */
  header?: React.ReactNode;
  /** Usually a TabBar. Pads by the bottom safe area. */
  footer?: React.ReactNode;
  /** A Sheet, ActionSheet or Toast, rendered above the body. Give them `inline`. */
  overlay?: React.ReactNode;
  /** Body padding as [rows, cols]. Default [1, 2]. */
  pad?: [number, number];
  /** Width in columns. Default: fill the parent. */
  cols?: number;
  /** Height in rows. Default: the viewport (100dvh). */
  rows?: number;
  /** Draw a phone-sized frame, for docs and previews. */
  device?: boolean;
  /** Pull to refresh: called on release past three rows; the Spinner shows until the promise settles. */
  onRefresh?: () => void | Promise<unknown>;
  /** Words beside the Spinner while refreshing. Default 'refreshing'. */
  refreshLabel?: string;
  /** Back swipe: drag right from the left edge to call it. */
  onBack?: () => void;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function MobileScreen(props: MobileScreenProps): React.ReactElement;

export interface AppBarAction {
  /** One character, e.g. '/', '+', '≡'. */
  icon?: string;
  /** Accessible name; shown when there is no icon. */
  label: string;
  onClick?: React.MouseEventHandler<HTMLButtonElement>;
  tone?: Tone;
  key?: string;
}

export interface AppBarProps {
  title?: React.ReactNode;
  /** true shows "← back"; a string names the previous screen: "← inbox". */
  back?: boolean | string;
  onBack?: React.MouseEventHandler<HTMLButtonElement>;
  /** At most two; put the rest in an ActionSheet behind '≡'. */
  actions?: AppBarAction[];
  className?: string;
  style?: React.CSSProperties;
  /** A second line under the rule, such as a SegmentedControl or a search TextInput. */
  children?: React.ReactNode;
}
export declare function AppBar(props: AppBarProps): React.ReactElement;

export interface TabBarItem {
  /** One character. Default '•'. */
  icon?: string;
  label: string;
  /** A count shown on a highlight fill beside the icon. */
  badge?: number | string | false;
  key?: string;
}

export interface TabBarProps {
  items: TabBarItem[];
  /** Pass it to control the active tab. */
  active?: number;
  /** Starting tab when uncontrolled. Default 0. */
  defaultActive?: number;
  onChange?: (index: number) => void;
  /** Accessible name of the nav. Default 'Main'. */
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
export declare function TabBar(props: TabBarProps): React.ReactElement;

export interface CellProps {
  title: React.ReactNode;
  /** Second line in fg-muted; makes the row four rows tall. */
  description?: React.ReactNode;
  /** One character, accent. */
  icon?: string;
  /** Right-aligned, fg-muted. */
  value?: React.ReactNode;
  /** Makes the whole row a button. */
  onClick?: React.MouseEventHandler<HTMLElement>;
  /** Makes the whole row a link. */
  href?: string;
  /** Force the › on or off. Default: on for tappable rows without a toggle, check or trailing mark. */
  chevron?: boolean;
  /** Colours the title. */
  tone?: 'error' | 'accent' | 'highlight';
  /** Turns the row into a switch with this state. */
  toggle?: boolean;
  onToggle?: (next: boolean) => void;
  /** Adds a ✓ column; pair with role 'radio' for single choice. */
  selected?: boolean;
  /** A toggle row: a success ✓ when true, blank when false; pair with role 'menuitemcheckbox'. */
  checked?: boolean;
  role?: 'radio' | 'menuitem' | 'menuitemradio' | 'switch' | string;
  disabled?: boolean;
  /** A small non-interactive mark, such as a Badge. */
  trailing?: React.ReactNode;
  /** Buttons behind the row, revealed by swiping left. Offer them elsewhere too. */
  actions?: Array<{ label: string; tone?: 'error' | 'accent'; onSelect?: (action: { label: string }) => void; key?: string }>;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Cell(props: CellProps): React.ReactElement;

export interface CellGroupProps {
  /** Set into the top border. */
  title?: React.ReactNode;
  /** Default 'accent'. */
  titleColor?: ColorRef;
  /** A note under the group, fg-muted. */
  footer?: React.ReactNode;
  className?: string;
  style?: React.CSSProperties;
  /** Cells. */
  children?: React.ReactNode;
}
export declare function CellGroup(props: CellGroupProps): React.ReactElement;

export interface SegmentedControlProps<V = string> {
  /** Two to four. */
  options: Option<V>[];
  value?: V;
  defaultValue?: V;
  onChange?: (value: V) => void;
  /** Accessible name of the group. */
  label?: string;
  /** Stretch to the full width with equal segments. */
  block?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function SegmentedControl<V = string>(props: SegmentedControlProps<V>): React.ReactElement;

export interface SheetProps {
  title?: React.ReactNode;
  /** Default true. Setting false plays the exit and then unmounts. */
  open?: boolean;
  /** Drag down, scrim tap, × or Escape. */
  onClose?: () => void;
  /** Usually two Buttons, affirmative first. */
  actions?: React.ReactNode;
  /** Default true: shows × beside the title. */
  closable?: boolean;
  /** Position inside the nearest positioned parent (a MobileScreen) instead of the viewport. */
  inline?: boolean;
  /** Default true: the panel takes focus when it opens. */
  autoFocus?: boolean;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Sheet(props: SheetProps): React.ReactElement | null;

export interface ActionSheetItem {
  label?: string;
  /** One character, drawn in a bg-control tile. */
  icon?: string;
  /** A fg-muted line under the label. */
  description?: React.ReactNode;
  /** 'error' for a destructive action; put it last. */
  tone?: 'error' | 'accent' | 'highlight';
  disabled?: boolean;
  /** Makes the row a toggle with a ✓ when true. */
  checked?: boolean;
  /** Opens these items in the same sheet, with a back row. Shows ›. */
  submenu?: ActionSheetItem[];
  /** A rule between groups; other fields are ignored. */
  divider?: boolean;
  /** Leave the sheet open after choosing (for toggles). */
  keepOpen?: boolean;
  onSelect?: (item: ActionSheetItem) => void;
  key?: string;
}

export interface ActionSheetProps {
  items: ActionSheetItem[];
  open?: boolean;
  onClose?: () => void;
  /** Called with the chosen item, after its onSelect. */
  onAction?: (item: ActionSheetItem) => void;
  title?: React.ReactNode;
  /** One fg-muted line under the title. */
  description?: React.ReactNode;
  /** Default 'Cancel'. */
  cancelLabel?: string;
  inline?: boolean;
  className?: string;
}
export declare function ActionSheet(props: ActionSheetProps): React.ReactElement | null;

export interface ToastProps {
  message: React.ReactNode;
  /** Sets the mark (✓ * ! •) and the frame colour. */
  tone?: 'success' | 'error' | 'warning' | 'info';
  /** Override the mark character. */
  mark?: string;
  /** One word, e.g. 'undo'. Closes the toast after onClick. */
  action?: { label: string; onClick?: () => void };
  /** Default true. */
  open?: boolean;
  onClose?: () => void;
  /** Milliseconds before onClose. Default 4000; 0 keeps it. Paused while touched, hovered or focused. */
  duration?: number;
  /** Rows above the bottom safe area. Default 4, one row above a TabBar. */
  offset?: number;
  inline?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Toast(props: ToastProps): React.ReactElement | null;

export type MotionKind = 'glide' | 'snap' | 'terminal';

export type MotionName =
  | 'print' | 'clear' | 'drop' | 'lift' | 'type' | 'backspace' | 'fade-in' | 'fade-out'
  | 'flash' | 'shake' | 'bell' | 'roll-in' | 'roll-out';

export interface MotionScopeProps {
  /** Default 'glide'. The nearest scope wins. */
  kind?: MotionKind;
  as?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function MotionScope(props: MotionScopeProps): React.ReactElement;

export interface MotionProps {
  /** Default 'print'. */
  name?: MotionName;
  /** Stagger position; from 12 on, items arrive together. */
  index?: number;
  /** Columns to reveal, for 'type' and 'backspace'. Default 24. */
  cols?: number;
  /** Change it to play the animation again. */
  replay?: string | number;
  as?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Motion(props: MotionProps): React.ReactElement;

export interface PresenceProps {
  show: boolean;
  /** Default 'print'. */
  enter?: MotionName;
  /** Default 'clear'. */
  exit?: MotionName;
  /** Close the height after the exit so the rows below slide up. */
  collapse?: boolean;
  /** Stagger position for the first entrance only. */
  index?: number;
  /** false skips the entrance on first mount. Default true. */
  appear?: boolean;
  onExited?: () => void;
  as?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Presence(props: PresenceProps): React.ReactElement | null;

export interface StaggerProps {
  /** Default 'print'. */
  name?: MotionName;
  as?: string;
  itemAs?: string;
  itemClassName?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Stagger(props: StaggerProps): React.ReactElement;

export interface SwapProps {
  /** When it changes, the old child rolls out and the new one rolls in. */
  swapKey: string | number | boolean;
  /** Default 'roll-in'. */
  enter?: MotionName;
  /** Default 'roll-out'. */
  exit?: MotionName;
  'aria-live'?: 'polite' | 'assertive' | 'off';
  as?: string;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
export declare function Swap(props: SwapProps): React.ReactElement;

export interface ScreenStackProps {
  /** Changes when the screen changes. */
  screenKey: string | number;
  /** Higher is forward: a stack's depth, or a tab's index. Default 0. */
  order?: number;
  /** How this change moves. Default 'push'. */
  kind?: 'push' | 'tab';
  className?: string;
  style?: React.CSSProperties;
  /** The current screen. */
  children?: React.ReactNode;
}
export declare function ScreenStack(props: ScreenStackProps): React.ReactElement;

export interface SkeletonProps {
  /** Default 'text'. */
  variant?: 'text' | 'block' | 'cell';
  /** Width in columns for 'text' and 'block'. Default 24. */
  cols?: number;
  /** 'text': number of lines; the last of several is 60% wide. Default 1. */
  lines?: number;
  /** 'block': height in rows. Default 3. */
  rows?: number;
  /** 'cell': how many placeholder Cells. Default 3. */
  count?: number;
  /** 'cell': show an icon column. */
  icon?: boolean;
  /** 'cell': a second line. Default true. */
  description?: boolean;
  /** 'cell': a value at the right. Default true. */
  value?: boolean;
  /** Read out to screen readers, e.g. 'Loading messages'. Without it the skeleton is hidden from them. */
  label?: string;
  /** No sweep. Reduced motion does the same. */
  still?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
export declare function Skeleton(props: SkeletonProps): React.ReactElement;

export interface EmptyStateProps {
  title: React.ReactNode;
  description?: React.ReactNode;
  /** One Button. */
  action?: React.ReactNode;
  /** Default: a rounded Box with a '>' prompt and a blinking cursor. false hides it. */
  mark?: React.ReactNode | false;
  /** Default 'print'. */
  motion?: MotionName;
  role?: string;
  className?: string;
  style?: React.CSSProperties;
}
export declare function EmptyState(props: EmptyStateProps): React.ReactElement;

export interface PickerOption<V = string | number> {
  label: React.ReactNode;
  value: V;
  disabled?: boolean;
}
export interface PickerColumn<V = string | number> {
  options: Array<PickerOption<V>>;
  value?: V;
  /** Accessible name of the column. */
  label?: string;
  align?: 'start' | 'end';
  /** Fixed width in columns (9px cells). */
  cols?: number;
  key?: string;
  onChange?: (value: V, index: number) => void;
}
export interface PickerProps<V = string | number> {
  /** One column. */
  options?: Array<PickerOption<V>>;
  value?: V;
  /** Several columns; then onChange gets the column index first. */
  columns?: Array<PickerColumn<V>>;
  onChange?: ((value: V, index: number) => void) | ((column: number, value: V, index: number) => void);
  /** Rows shown, odd. Default 5 (270px). */
  rows?: number;
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** A wheel of 54px rows that snaps under a bg-raised band. */
export declare function Picker<V = string | number>(props: PickerProps<V>): React.ReactElement;

export interface ChooserItem<V = string | number> {
  label: React.ReactNode;
  value: V;
  /** Muted text after the label. */
  hint?: React.ReactNode;
  disabled?: boolean;
  key?: string;
}
export interface ChooserProps<V = string | number> {
  /** Strings or numbers become { label, value }. */
  items: Array<ChooserItem<V> | string | number>;
  value?: V;
  defaultValue?: V;
  /** Called as the cursor moves: moving is choosing. */
  onChange?: (value: V, index: number) => void;
  /** Enter, Space, or a tap on the current row. */
  onActivate?: (value: V, index: number) => void;
  /**
   * 'fisheye' (default): rows shrink and close up with distance from the cursor, so more fit; for
   * seeing as many options as possible. 'drum': the cursor stays in the middle and a few rows bulge
   * like the Picker; for a short look at a few. 'flat': no depth. Reduced motion always gets 'flat'.
   */
  depth?: 'fisheye' | 'drum' | 'flat';
  /** How strong the depth is. Default 'medium'. */
  strength?: 'subtle' | 'medium' | 'strong' | number;
  /** Height in rows. Default 9 (7 in a MobileScreen), 5 for 'drum'. Rows are 18px, 54px in a MobileScreen. */
  rows?: number;
  /** Width in columns. */
  cols?: number;
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** A list you scroll, drag or step through to choose, with optional depth. */
export declare function Chooser<V = string | number>(props: ChooserProps<V>): React.ReactElement;

/* ------------------------------------------------------------------
 * Icons and keys
 * ------------------------------------------------------------------ */
export interface IconProps {
  /** A name from TUI.icons ('branch', 'folder', 'lang-go'…), a Nerd Fonts codepoint (0xF0219), or the character. */
  name?: string | number;
  /** A file name: picks the icon and tone for it. */
  file?: string;
  /** With file: it is a folder. */
  dir?: boolean;
  /** With file and dir: show the open folder. */
  open?: boolean;
  tone?: Tone;
  color?: ColorRef;
  /** Accessible name. Without one the icon is decoration and hidden from screen readers. */
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** A Nerd Font glyph (TUI Symbols) in one cell. */
export declare function Icon(props: IconProps): React.ReactElement;

export interface KbdProps {
  /** "ctrl+k", or ["ctrl", "shift", "p"]. */
  keys?: string | string[];
  children?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** A key as a terminal user types it. */
export declare function Kbd(props: KbdProps): React.ReactElement;

/* ------------------------------------------------------------------
 * Data
 * ------------------------------------------------------------------ */
export interface SparklineProps {
  values: Array<number | null>;
  /** Width in columns; the values are resampled to fit. Default one column per value. */
  cols?: number;
  min?: number;
  max?: number;
  /** Default 'chart-1'. */
  color?: ColorRef;
  /** Spoken before the summary. */
  label?: string;
  /** Draw in once. Default true. */
  reveal?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
/** A trend in one row of eighth blocks. */
export declare function Sparkline(props: SparklineProps): React.ReactElement;

export interface BarDatum {
  label: string;
  value: number;
  color?: ColorRef;
  key?: string;
}
export interface BarChartProps {
  data: BarDatum[];
  /** Length of the longest bar in columns (horizontal). Default 30. */
  cols?: number;
  orientation?: 'horizontal' | 'vertical';
  /** Height in rows (vertical). Default 6. */
  rows?: number;
  /** Width of each bar in columns (vertical). Default 2. */
  barCols?: number;
  /** Columns between bars (vertical). Default 1. */
  gap?: number;
  max?: number;
  unit?: string;
  digits?: number;
  labelCols?: number;
  /** Default true. */
  showValue?: boolean;
  color?: ColorRef;
  label?: string;
  reveal?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
/** Bars of whole blocks with an eighth-block tip. */
export declare function BarChart(props: BarChartProps): React.ReactElement;

export interface LineSeries {
  name: string;
  values: Array<number | null>;
  color?: ColorRef;
}
export interface LineChartProps {
  series?: LineSeries[];
  /** One series, named by label. */
  values?: Array<number | null>;
  /** Plot width in columns (2 dots each). Default 40. */
  cols?: number;
  /** Plot height in rows (4 dots each). Default 8. */
  rows?: number;
  min?: number;
  max?: number;
  digits?: number;
  /** Labels spread along the x axis, first at the left, last at the right. */
  xLabels?: string[];
  /** Dots under the first series. */
  fill?: boolean;
  /** false hides the y axis. */
  axis?: boolean;
  /** Show the legend for a single series too. */
  legend?: boolean;
  label?: string;
  reveal?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
/** Lines plotted in Braille dots, 2 x 4 per cell. */
export declare function LineChart(props: LineChartProps): React.ReactElement;

export interface HeatmapProps {
  /** Rows of values. */
  data: Array<Array<number | null>>;
  rowLabels?: string[];
  colLabels?: string[];
  /** Print every nth column label. */
  colStep?: number;
  /** Columns per cell. Default 2 (square). */
  cellCols?: number;
  /** Default 0. */
  min?: number;
  max?: number;
  color?: ColorRef;
  unit?: string;
  /** Mark for an empty cell. Default '·'. */
  empty?: string;
  legend?: boolean;
  lowLabel?: string;
  highLabel?: string;
  label?: string;
  reveal?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
/** A grid of values as shade blocks: ░ ▒ ▓ █. */
export declare function Heatmap(props: HeatmapProps): React.ReactElement;

export interface GaugeThreshold {
  /** 0 to 1. */
  at: number;
  tone: Tone;
  word: string;
}
export interface GaugeProps {
  /** 0 to 1. */
  value: number;
  label?: string;
  labelCols?: number;
  /** Track width in columns. Default 24. */
  cols?: number;
  thresholds?: GaugeThreshold[];
  /** Tone below every threshold. Default 'success'. */
  tone?: Tone;
  /** Word below every threshold, such as 'ok'. */
  word?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** A meter with limits; past one, its tone and word. */
export declare function Gauge(props: GaugeProps): React.ReactElement;

export interface StatProps {
  label: React.ReactNode;
  value: number | string;
  unit?: string;
  /** Cell scale of the value. Default 4. */
  size?: 2 | 3 | 4;
  delta?: number | string;
  /** Which way is good. Default 'up'. */
  goodWhen?: 'up' | 'down';
  deltaTone?: Tone;
  deltaUnit?: string;
  deltaDigits?: number;
  caption?: string;
  trend?: number[];
  trendCols?: number;
  trendColor?: ColorRef;
  tone?: Tone;
  digits?: number;
  format?: (value: number | string) => string;
  /** Roll time in ms. Default 420 (duration-slow). */
  duration?: number;
  className?: string;
  style?: React.CSSProperties;
}
/** The one number a screen is about. */
export declare function Stat(props: StatProps): React.ReactElement;

/* ------------------------------------------------------------------
 * Code and output
 * ------------------------------------------------------------------ */
export type CodeLanguage = 'js' | 'ts' | 'jsx' | 'tsx' | 'python' | 'go' | 'rust' | 'shell' | 'json' | 'yaml' | 'toml' | 'css' | 'html' | 'sql' | 'plain' | string;

export interface CodeBlockProps {
  code?: string;
  children?: string;
  /** Default: from the title's extension, else 'plain'. */
  language?: CodeLanguage;
  /** A file name, shown with its icon on the top border. */
  title?: string;
  cols?: number;
  rows?: number;
  startLine?: number;
  /** Default: on for more than one line. */
  lineNumbers?: boolean;
  /** Line numbers to lift onto bg-raised. */
  highlight?: number[];
  /** Gutter marks by line number. */
  markers?: Record<number, { char?: string; tone?: Tone }>;
  /** Default true. */
  showLanguage?: boolean;
  /** false: no frame. */
  frame?: boolean;
  variant?: BoxProps['variant'];
  color?: ColorRef;
  className?: string;
  style?: React.CSSProperties;
}
/** Highlighted source in a rounded frame. */
export declare function CodeBlock(props: CodeBlockProps): React.ReactElement;

export interface DiffProps {
  /** A unified diff. */
  patch?: string;
  oldText?: string;
  newText?: string;
  title?: string;
  language?: CodeLanguage;
  /** Side by side. */
  split?: boolean;
  /** Lines around each change when comparing texts. Default 3. */
  context?: number;
  cols?: number;
  frame?: boolean;
  variant?: BoxProps['variant'];
  color?: ColorRef;
  className?: string;
  style?: React.CSSProperties;
}
/** A change, unified or side by side. */
export declare function Diff(props: DiffProps): React.ReactElement;

export interface LogLine {
  text?: string;
  time?: string;
  level?: 'debug' | 'info' | 'warn' | 'error' | 'fatal';
  fields?: Record<string, string | number | boolean>;
}
export interface LogProps {
  /** Text with ANSI escapes, one line per entry, or one string. */
  lines: Array<string | LogLine> | string;
  rows?: number;
  cols?: number;
  /** Stick to the newest line. Default true. */
  follow?: boolean;
  filter?: string;
  /** 'mark' (default) highlights matches; 'hide' drops lines without one. */
  filterMode?: 'mark' | 'hide';
  lineNumbers?: boolean;
  wrap?: boolean;
  /** 'theme' (default) maps ANSI colours to tones; 'ansi' uses the ansi-* tokens. */
  palette?: 'theme' | 'ansi';
  label?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** Terminal output that follows its tail. */
export declare function Log(props: LogProps): React.ReactElement;

export interface TracebackFrame {
  file: string;
  line: number;
  fn?: string;
  language?: CodeLanguage;
  source?: { start: number; lines: string[] };
}
export interface TracebackProps {
  frames: TracebackFrame[];
  error: { type: string; message: string };
  title?: string;
  cols?: number;
  className?: string;
  style?: React.CSSProperties;
}
/** An exception the way Rich prints one. */
export declare function Traceback(props: TracebackProps): React.ReactElement;

export interface MarkdownProps {
  source?: string;
  children?: string;
  cols?: number;
  className?: string;
  style?: React.CSSProperties;
}
/** Markdown drawn in Glamour's style. HTML in it is never run. */
export declare function Markdown(props: MarkdownProps): React.ReactElement;

export interface BlockTextProps {
  text?: string;
  children?: string;
  /** 1: a pixel is half a cell. 2: a pixel is two cells. Default 1. */
  scale?: 1 | 2;
  /** Default 'accent'. */
  color?: ColorRef;
  shadow?: boolean;
  /** Default 'border'. */
  shadowColor?: ColorRef;
  reveal?: boolean;
  className?: string;
  style?: React.CSSProperties;
}
/** Letters drawn in pixels on the grid. */
export declare function BlockText(props: BlockTextProps): React.ReactElement;

/* ------------------------------------------------------------------
 * Commands
 * ------------------------------------------------------------------ */
export interface Command {
  id?: string;
  label: string;
  /** A name from TUI.icons. */
  icon?: string;
  group?: string;
  shortcut?: string;
  /** Searched, not shown. */
  keywords?: string;
  run?: () => void;
}
export interface CommandPaletteProps {
  commands: Command[];
  onRun?: (command: Command) => void;
  /** "mod+k": ctrl, or cmd on a Mac. */
  hotkey?: string;
  open?: boolean;
  defaultOpen?: boolean;
  onOpen?: () => void;
  onClose?: () => void;
  /** In the page instead of floating. */
  inline?: boolean;
  defaultQuery?: string;
  autoFocus?: boolean;
  /** Default 56. */
  cols?: number;
  /** Visible rows. Default 8. */
  maxRows?: number;
  placeholder?: string;
  /** Default '>'. */
  prompt?: string;
  title?: React.ReactNode;
  emptyText?: string;
  /** Default true. */
  closeOnRun?: boolean;
  /** Default true: esc clears the query before it closes. */
  escapeClears?: boolean;
  label?: string;
  id?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** A fuzzy finder in the manner of fzf. */
export declare function CommandPalette(props: CommandPaletteProps): React.ReactElement | null;

export interface KeyNode {
  label: string;
  run?: () => void;
  children?: Record<string, KeyNode>;
}
export interface WhichKeyProps {
  keymap: Record<string, KeyNode>;
  /** Default ' ' (space). */
  leader?: string;
  /** ms before the panel shows. Default 300. */
  delay?: number;
  /** Controlled path of keys after the leader; null when closed. */
  path?: string[] | null;
  defaultPath?: string[] | null;
  onPathChange?: (path: string[] | null) => void;
  onRun?: (path: string[], node: KeyNode) => void;
  onMiss?: (path: string[]) => void;
  /** Show as soon as the path is set, for docs. */
  inline?: boolean;
  cols?: number;
  /** Width of each entry. Default 22. */
  colCols?: number;
  title?: string;
  /** false hides the closed hint. */
  hint?: boolean;
  hintText?: string;
  className?: string;
  style?: React.CSSProperties;
}
/** The keys you can press next. */
export declare function WhichKey(props: WhichKeyProps): React.ReactElement | null;

/* ------------------------------------------------------------------
 * Dev tools
 * ------------------------------------------------------------------ */
export interface GridIssue {
  element: Element;
  rule: 'position' | 'size' | 'font-size' | 'line-height' | 'column';
  detail: string;
}
export interface GridLintProps {
  on?: boolean;
  defaultOn?: boolean;
  /** e.g. "ctrl+g". */
  hotkey?: string;
  badge?: boolean;
  /** px. Default 0.6. */
  tolerance?: number;
  /** ms after a change before checking. Default 600. */
  settle?: number;
  onReport?: (issues: GridIssue[]) => void;
  className?: string;
  style?: React.CSSProperties;
  children?: React.ReactNode;
}
/** Draws the grid and outlines what is off it. */
export declare function GridLint(props: GridLintProps): React.ReactElement;
export declare function gridLint(root: Element, opts?: { tolerance?: number }): GridIssue[];

export interface SnapshotCell {
  ch: string;
  fg?: [number, number, number] | null;
  bg?: [number, number, number] | null;
  bold?: boolean;
  italic?: boolean;
  underline?: boolean;
  /** Cell scale of big text. */
  scale?: number;
  /** Covered by a bigger character. */
  cont?: boolean;
}
export declare function snapshot(root: Element, opts?: { format?: 'text' | 'ansi' | 'svg' }): string;
export declare function snapshot(root: Element, opts: { format: 'grid' }): { width: number; height: number; cells: SnapshotCell[]; background: [number, number, number] };

declare global {
  interface Window {
    TUI: {
      Screen: typeof Screen;
      Text: typeof Text;
      Typewriter: typeof Typewriter;
      Box: typeof Box;
      Dialog: typeof Dialog;
      Desktop: typeof Desktop;
      Window: typeof Window;
      Badge: typeof Badge;
      Button: typeof Button;
      Field: typeof Field;
      TextInput: typeof TextInput;
      TextArea: typeof TextArea;
      Select: typeof Select;
      MultiSelect: typeof MultiSelect;
      List: typeof List;
      Table: typeof Table;
      Tree: typeof Tree;
      Tabs: typeof Tabs;
      Spinner: typeof Spinner;
      Progress: typeof Progress;
      Paginator: typeof Paginator;
      Help: typeof Help;
      StatusBar: typeof StatusBar;
      Checkbox: typeof Checkbox;
      RadioGroup: typeof RadioGroup;
      Switch: typeof Switch;
      ComboBox: typeof ComboBox;
      SpinBox: typeof SpinBox;
      Slider: typeof Slider;
      MenuBar: typeof MenuBar;
      Menu: typeof Menu;
      ContextMenu: typeof ContextMenu;
      Toolbar: typeof Toolbar;
      Splitter: typeof Splitter;
      ScrollArea: typeof ScrollArea;
      Tooltip: typeof Tooltip;
      TreeView: typeof TreeView;
      Calendar: typeof Calendar;
      DateEdit: typeof DateEdit;
      Rule: typeof Rule;
      TabView: typeof TabView;
      ColorPicker: typeof ColorPicker;
      ColorDialog: typeof ColorDialog;
      FileDialog: typeof FileDialog;
      DockArea: typeof DockArea;
      MobileScreen: typeof MobileScreen;
      AppBar: typeof AppBar;
      TabBar: typeof TabBar;
      Cell: typeof Cell;
      CellGroup: typeof CellGroup;
      SegmentedControl: typeof SegmentedControl;
      Sheet: typeof Sheet;
      ActionSheet: typeof ActionSheet;
      Toast: typeof Toast;
      MotionScope: typeof MotionScope;
      Motion: typeof Motion;
      Presence: typeof Presence;
      Stagger: typeof Stagger;
      Swap: typeof Swap;
      ScreenStack: typeof ScreenStack;
      Skeleton: typeof Skeleton;
      EmptyState: typeof EmptyState;
      Picker: typeof Picker;
      Chooser: typeof Chooser;
      Icon: typeof Icon;
      Kbd: typeof Kbd;
      Sparkline: typeof Sparkline;
      BarChart: typeof BarChart;
      LineChart: typeof LineChart;
      Heatmap: typeof Heatmap;
      Gauge: typeof Gauge;
      Stat: typeof Stat;
      CodeBlock: typeof CodeBlock;
      Diff: typeof Diff;
      Log: typeof Log;
      Traceback: typeof Traceback;
      Markdown: typeof Markdown;
      BlockText: typeof BlockText;
      CommandPalette: typeof CommandPalette;
      WhichKey: typeof WhichKey;
      GridLint: typeof GridLint;
      icons: Record<string, number>;
      iconChar: (name: string | number) => string;
      fileIcon: (name: string, isDir?: boolean, open?: boolean) => [string, Tone];
      highlight: (code: string, language?: CodeLanguage) => Array<Array<[string, string | null]>>;
      fuzzyMatch: (query: string, text: string) => { score: number; hits: number[] } | null;
      gridLint: typeof gridLint;
      snapshot: typeof snapshot;
      createMemoryFS: typeof createMemoryFS;
      cell: { width: 9; height: 18 };
    };
  }
}
