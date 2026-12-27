// A small recording host for windowless tests of the shipped GPUI views.
// Only child elements form the tree. Text stays with its immediate parent.
export function isHandler(value: unknown): value is (...args: Array<unknown>) => void {
  return typeof value === "function";
}

function member<T extends object>(target: T, key: PropertyKey): key is keyof T {
  return key in target;
}

function isElement(value: unknown): value is Element {
  return typeof value === "object" && value !== null && "nodes" in value && "findById" in value;
}

function append(node: Element, child: unknown) {
  if (isElement(child)) {
    node.nodes.push(child);
  } else if (typeof child === "string") {
    node.labels.push(child);
  }
}

export class Element {
  readonly nodes: Array<Element> = [];
  readonly labels: Array<string> = [];
  readonly calls: Record<string, Array<unknown>> = {};

  constructor(record?: (name: string, args: Array<unknown>) => void) {
    const proxy: Element = new Proxy(this, {
      get: (target, key: string) => {
        if (member(target, key)) {
          return target[key];
        }
        return (...args: Array<unknown>) => {
          record?.(key, args);
          const [first, next] = args;
          if (key === "child") {
            append(target, first);
          } else if (key === "children" && Array.isArray(first)) {
            for (const child of first) {
              append(target, child);
            }
          } else if (key === "map" && isHandler(first)) {
            first(proxy);
          } else if (key === "when") {
            if (first && isHandler(next)) {
              next(proxy);
            }
          } else {
            if ((key === "on_mouse_down" || key === "on_mouse_up") && typeof first === "string") {
              target.calls[key + ":" + first] = [next];
            }
            target.calls[key] = args;
          }
          return proxy;
        };
      },
    });
    return proxy;
  }

  find(matches: (node: Element) => boolean): Element | undefined {
    if (matches(this)) {
      return this;
    }
    for (const child of this.nodes) {
      const match = child.find(matches);
      if (match) {
        return match;
      }
    }
  }

  findById(id: string) {
    return this.find((node) => node.calls.id?.[0] === id);
  }

  get(id: string) {
    const found = this.findById(id);
    if (!found) {
      throw new Error(`View did not render ${id}`);
    }
    return found;
  }

  handler(name: string) {
    const callback = this.calls[name]?.[0];
    if (!isHandler(callback)) {
      throw new Error(`View did not register ${name}`);
    }
    return (event: object = {}, cx?: unknown) => {
      callback(name === "on_key_down" ? { modifiers: {}, ...event } : event, cx);
    };
  }
}

export const element = () => new Element();
