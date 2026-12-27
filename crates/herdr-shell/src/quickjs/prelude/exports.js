globalThis.__gpui = {
  __element: element,
  View,
  div: () => element(__div()),
  h_flex: () => element(__h_flex()),
  v_flex: () => element(__v_flex()),
  svg: (path) => element(__svg(String(path))),
  image: (path) => element(__image(String(path))),
  PathBuilder: {
    fill: () => pathBuilder(true, 0),
    stroke: (width) => pathBuilder(false, finitePositive(width, "stroke width")),
  },
  Background: {
    solid: (color) => background("solid", [String(color)]),
    stop: (color, percentage) => {
      if (typeof percentage !== "number" || !Number.isFinite(percentage))
        throw new TypeError("background stop percentage must be finite");
      return Object.freeze({ __backgroundStop: true, color: String(color), percentage });
    },
    linear_gradient: (angle, from, to) => {
      angle = Number(angle);
      if (!Number.isFinite(angle)) throw new TypeError("linear gradient angle must be finite");
      const stop = (value, fallback, name) => {
        if (typeof value === "string") return [value, fallback];
        if (!value?.__backgroundStop)
          throw new TypeError(name + " must be a color or Background.stop(color, percentage)");
        return [value.color, value.percentage];
      };
      const a = stop(from, 0, "gradient from stop");
      const b = stop(to, 1, "gradient to stop");
      return background("linear-gradient", [String(angle), a[0], String(a[1]), b[0], String(b[1])]);
    },
    pattern_slash: (color, width, interval) =>
      background("pattern-slash", [
        String(color),
        String(finitePositive(width, "pattern width")),
        String(finitePositive(interval, "pattern interval")),
      ]),
    checkerboard: (color, size) =>
      background("checkerboard", [String(color), String(finitePositive(size, "checkerboard size"))]),
  },
  component: (module, name) => ({
    new: (id, props) => {
      if (typeof id !== "string" || id.length === 0) {
        throw new TypeError("a component needs a non-empty string id");
      }
      return element(__component(String(module), String(name), id, props ?? {}));
    },
  }),
  __context_members: contextMembers,
  Button: { new: (id) => element(__button(String(id))) },
  Link: { new: (id) => element(__link(String(id))) },
  Checkbox: { new: (id) => element(__checkbox(String(id))) },
  Switch: { new: (id) => element(__switch(String(id))) },
  Tabs: { new: (id) => element(__tabs(String(id))) },
  Tab: { new: (id) => element(__tab(String(id))) },
  Progress: { new: (id) => element(__progress(String(id))) },
  // Base's own shape: a root that chooses between two slots, and two slot
  // types that are not elements on their own.
  Accordion: { new: (id) => element(__accordion(String(id))) },
  AccordionItem: { new: () => element(__accordion_item()) },
  // `AccordionHeader::new` takes the trigger, exactly as `Popup.new` takes
  // its own: a heading whose button arrived later would be a heading that
  // announced nothing for a frame.
  AccordionHeader: {
    new: (trigger) => {
      if (typeof trigger?.__id !== "number") {
        throw new TypeError(
          "AccordionHeader.new(trigger) expects an AccordionTrigger element: the heading owns the button that opens the item, and base has none of its own",
        );
      }
      return element(__accordion_header()).trigger(trigger);
    },
  },
  AccordionPanel: { new: () => element(__accordion_panel()) },
  AccordionTrigger: { new: (id) => element(__accordion_trigger(String(id))) },
  Pagination: { new: (id) => element(__pagination(String(id))) },
  // Not a component: the one thing base contributes that a script cannot
  // write for itself is which page numbers to show, and that is arithmetic.
  // Called during `render`, once, and the buttons are built from what it
  // answers.
  pagination_items: (current_page, total_pages, visible_pages) =>
    __pagination_items(
      Number(current_page),
      Number(total_pages),
      visible_pages === undefined ? 7 : Number(visible_pages),
    ),
  Avatar: { new: () => element(__avatar()) },
  AvatarImage: { new: (path) => element(__avatar_image(String(path))) },
  AvatarFallback: { new: () => element(__avatar_fallback()) },
  ProgressTrack: { new: () => element(__progress_track()) },
  ProgressIndicator: { new: () => element(__progress_indicator()) },
  fps_monitor: () => element(__fps_monitor()),
  show_fps_monitor: (options) => __show_fps_monitor(options),
  hide_fps_monitor: () => __hide_fps_monitor(),
  fps_monitor_visible: () => __fps_monitor_visible(),
  Radio: { new: (id) => element(__radio(String(id))) },
  Toggle: { new: (id) => element(__toggle(String(id))) },
  RadioGroup: { new: (id) => element(__radio_group(String(id))) },
  ToggleGroup: { new: (id) => element(__toggle_group(String(id))) },
  Table: { new: (id) => element(__table(String(id))) },
  TableHeader: { new: (id) => element(__table_header(String(id))) },
  TableBody: { new: (id) => element(__table_body(String(id))) },
  TableCaption: { new: (id) => element(__table_caption(String(id))) },
  // Free functions, not `Type.new(...)`, because that is what base exports:
  // the group has no type a script ever names.
  h_resizable: (id) => element(__h_resizable(String(id))),
  v_resizable: (id) => element(__v_resizable(String(id))),
  resizable_panel: resizablePanel,
  TableRow: {
    new: (id, row_index) => element(__table_row(String(id), oneBased(row_index, "TableRow.new row index"))),
  },
  TableHead: {
    new: (id, column_index) => element(__table_head(String(id), oneBased(column_index, "TableHead.new column index"))),
  },
  TableCell: {
    new: (id, column_index) => element(__table_cell(String(id), oneBased(column_index, "TableCell.new column index"))),
  },
  Collapsible: { new: () => element(__collapsible()) },
  Popover: { new: (id) => element(__popover(String(id))) },
  HoverCard: { new: (id) => element(__hover_card(String(id))) },
  // The trigger is a constructor argument, as it is in base: a popup with no
  // trigger has no bounds to anchor to, so there is no useful moment between
  // `new` and the trigger being known.
  Popup: {
    new: (id, trigger) => {
      if (typeof trigger?.__id !== "number") {
        throw new TypeError(
          "Popup.new(id, trigger) expects the trigger element; a popup anchors its content to the trigger's bounds, so it cannot be built without one",
        );
      }
      return element(__popup(String(id))).trigger(trigger);
    },
  },
  Select: { new: (id) => element(__select(String(id))) },
  Combobox: { new: (id) => element(__combobox(String(id))) },
  DatePicker: {
    new: (id, focus_handle) => {
      if (typeof focus_handle?.__handle !== "number") {
        throw new TypeError(
          "DatePicker.new(id, focus_handle) expects a FocusHandle from cx.focus_handle(); the picker takes the keyboard through that handle, and base has no builder to supply one later",
        );
      }
      return element(__date_picker(String(id), focus_handle.__handle));
    },
  },
  // Free functions, not `VirtualList.new(...)`, because that is what base
  // exports: `v_virtual_list` and `h_virtual_list` are the whole of its
  // public surface, and the list has no type a script ever names.
  //
  // The count is a separate argument from the sizes, which base does not
  // separate — its one vector is both. See the `.d.ts` for why: mirroring it
  // would put one number per row across the boundary on every render.
  v_virtual_list: virtualList(__v_virtual_list, "v_virtual_list"),
  h_virtual_list: virtualList(__h_virtual_list, "h_virtual_list"),
  list: lazyList(__list, "list", true),
  uniform_list: lazyList(__uniform_list, "uniform_list", false),
  ScrollHandle: { new: () => scrollHandle(__scroll_new()) },
  VirtualListScrollHandle: { new: () => virtualScrollHandle(__virtual_scroll_new()) },
  Scrollbar: {
    new: (id) => element(__scrollbar(String(id))),
    // `horizontal` and `vertical` are `new` plus the orientation the group
    // containers already spell `axis`, so there is one word for orientation
    // in the whole API rather than a second one here.
    horizontal: (id) => element(__scrollbar(String(id))).axis("horizontal"),
    vertical: (id) => element(__scrollbar(String(id))).axis("vertical"),
  },
  InputState: {
    new: (options) => inputState(__input_state_new(options?.placeholder ?? null, options?.value ?? null)),
  },
  Input: { new: (state) => element(__input_element(state.__handle)) },

  NumberInput: {
    new: (state) => element(__number_input_element(state.__handle)),
  },
  // code editor uses the same value/event lifecycle as TextareaState.
  EditorState: {
    new: (options = {}) => {
      const handle = __editor_state_new(JSON.stringify(options));
      return {
        __handle: handle,
        selected_range: () => __editor_text_call(handle, "selected_range", []),
        set_selected_range: (range) => __editor_text_call(handle, "set_selected_range", [range]),
        replace: (text) => __editor_text_call(handle, "replace", [String(text)]),
        value: () => __editor_value(handle),
        set_value: (value) => __editor_set_value(handle, String(value)),
        on: (event, handler) => __editor_on(handle, String(event), handler),
        set_tab_size: (tab_size, hard_tabs = false) =>
          __editor_set_tab_size(handle, Number(tab_size), Boolean(hard_tabs)),
        focus: () => __editor_focus(handle),
        blur: () => __editor_blur(handle),
        set_soft_wrap: (wrap) => __editor_set_soft_wrap(handle, Boolean(wrap)),
        release: () => __editor_release(handle),
      };
    },
  },
  Editor: { new: (state) => element(__editor_element(state.__handle)) },
  TextareaState: {
    new: (options) =>
      textareaState(
        __textarea_state_new(
          options?.placeholder ?? null,
          options?.value ?? null,
          options?.rows === undefined || options?.rows === null
            ? null
            : oneBased(options.rows, "TextareaState.new rows"),
        ),
      ),
  },
  Textarea: { new: (state) => element(__textarea_element(state.__handle)) },
  TextView: {
    html: (id, text) => element(__text_view(String(id), String(text), "html")),
    markdown: (id, text) => element(__text_view(String(id), String(text), "markdown")),
  },
  CalendarState: { new: () => calendarState(__calendar_state_new()) },
  SliderState: {
    new: (options) => {
      const settings = options ?? {};
      const min = settings.min ?? 0;
      const max = settings.max ?? 100;
      const step = settings.step ?? 1;
      const scale = String(settings.scale ?? "linear");
      for (const [name, value] of [
        ["min", min],
        ["max", max],
        ["step", step],
      ]) {
        if (typeof value !== "number" || !Number.isFinite(value)) {
          throw new TypeError("SliderState.new " + name + " must be a finite number");
        }
      }
      if (max <= min) throw new TypeError("SliderState.new needs a max greater than its min");
      if (step <= 0) throw new TypeError("SliderState.new step must be greater than 0");
      if (!["linear", "logarithmic"].includes(scale)) {
        throw new TypeError("SliderState.new scale must be linear or logarithmic");
      }
      // A logarithmic scale maps through log(value / min), which has no
      // answer at or below zero. Base asserts on it, and an assertion in the
      // host is a lost application rather than a reported mistake.
      if (scale === "logarithmic" && min <= 0) {
        throw new TypeError("SliderState.new with a logarithmic scale needs a min greater than 0");
      }
      return sliderState(
        __slider_state_new(min, max, step, scale, sliderValues(settings.value ?? min, "SliderState.new value")),
      );
    },
  },
  Slider: { new: (state) => element(__slider_element(state.__handle)) },
  SliderTrack: { new: (state) => element(__slider_track_element(state.__handle)) },
  SliderIndicator: { new: (state) => element(__slider_indicator_element(state.__handle)) },
  SliderThumb: { new: (state) => element(__slider_thumb_element(state.__handle)) },
  OtpState: {
    new: (length, options) => {
      // A code of no cells accepts no keystroke and shows nothing, and a
      // typed-in length of six hundred thousand is a frozen window. Neither
      // is something base refuses, so it is refused here.
      if (!Number.isInteger(length) || length < 1 || length > 64) {
        throw new TypeError("OtpState.new(length) expects a whole number between 1 and 64");
      }
      const settings = options ?? {};
      return otpState(__otp_state_new(length, settings.value ?? null, Boolean(settings.masked)));
    },
  },
  OtpInput: { new: (state) => element(__otp_element(state.__handle)) },
  DockArea: {
    new: (id, options) => {
      const version = options?.version;
      if (version !== undefined && version !== null && (!Number.isSafeInteger(version) || version < 0)) {
        throw new TypeError("DockArea.new(id, options) version expects a whole, non-negative safe integer");
      }
      return dockArea(__dock_area_new(String(id), version ?? null));
    },
    // Not a method on an area: a builder is registered for the whole
    // application, and a layout is restored into whichever area asks for it.
    // Registering the same name twice replaces the class, which is what a hot
    // reload does.
    register_panel: (name, Class) => {
      if (typeof name !== "string" || name.length === 0) {
        throw new TypeError("DockArea.register_panel(name, Class) needs the name the panel is added under");
      }
      if (typeof Class !== "function" || !(Class.prototype instanceof View)) {
        throw new TypeError("DockArea.register_panel(name, Class) expects the View subclass the panel is rebuilt from");
      }
      return __dock_register_panel(name, Class);
    },
  },
  // Free functions, not `DockArea.element(...)`: the area is the state and
  // this is one description of it, the same split `v_virtual_list` has.
  dock_area: dockAreaElement,
  dock_content: () => element(__dock_content()),
};
