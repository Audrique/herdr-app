const contextMembers = (check) => ({
  theme: () => {
    check();
    return currentTheme();
  },
  open_url: (url) => {
    check();
    return __open_url(String(url));
  },
  read_from_clipboard: () => {
    check();
    return __clipboard_read_text();
  },
  write_to_clipboard: (text) => {
    check();
    return __clipboard_write_text(String(text));
  },
  focus_handle: () => {
    check();
    return focusHandle(__focus_handle_new());
  },
  // `App::bind_keys`, so `cx`. The keymap belongs to the application rather
  // than to a window, which is why binding a chord in one view makes it live
  // everywhere its `context` predicate matches.
  bind_keys: (bindings) => {
    check();
    if (!Array.isArray(bindings)) {
      throw new TypeError("cx.bind_keys(bindings) expects an array of { keystroke, action, context? }");
    }
    return __bind_keys(bindings);
  },
  new: (Class, props) => {
    check();
    if (typeof Class !== "function" || !(Class.prototype instanceof View)) {
      throw new TypeError("cx.new(Class, props) expects a View subclass");
    }
    return entity(__view_new(Class, props));
  },
  spawn: (body, opts) => {
    check();
    return __spawn(body, opts);
  },
  sleep: (ms) => {
    check();
    return __sleep(ms);
  },
  timer: {
    after: (ms, handler, opts) => {
      check();
      return __timer_after(ms, handler, opts);
    },
    every: (ms, handler, opts) => {
      check();
      return __timer_every(ms, handler, opts);
    },
  },
});
