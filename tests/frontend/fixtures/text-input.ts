type Handler<Host> = (event: object, context: Host) => void;

export class TextInput<Host> {
  private text = "";
  private range = { start: 0, end: 0 };
  readonly handlers: Record<string, Handler<Host>> = {};
  private readonly cx: Host;
  private readonly onFocus?: (input: TextInput<Host>) => void;

  constructor(cx: Host, onFocus?: (input: TextInput<Host>) => void) {
    this.cx = cx;
    this.onFocus = onFocus;
  }

  on(event: string, handler: Handler<Host>) {
    this.handlers[event] = handler;
  }

  submit() {
    this.handlers.submit({}, this.cx);
  }

  focus() {
    this.onFocus?.(this);
    this.handlers.focus?.({}, this.cx);
  }

  value() {
    return this.text;
  }

  set_value(text: string) {
    this.text = text;
    this.range = { start: text.length, end: text.length };
  }

  selected_range() {
    return this.range;
  }

  set_selected_range(range: typeof this.range) {
    this.range = range;
  }
}
