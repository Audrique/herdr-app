import type { Batch, BrowserInput, Size } from "../../types/browser.js";
import type { JsonObject } from "../../shared/json.js";

// Keep JSON decoding at the two input boundaries. Unknown CDP notifications
// are normal. A malformed message for a method we use retires the session.
export function isObject(value: unknown): value is JsonObject {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function size(value: unknown): value is Size {
  return isObject(value) && typeof value.width === "number" && typeof value.height === "number";
}

function input(value: unknown): value is BrowserInput {
  if (!isObject(value)) {
    return false;
  }
  switch (value.action) {
    case "open":
      return typeof value.data === "string";
    case "back":
    case "forward":
    case "reload":
      return value.data === undefined;
    case "resize":
      return size(value.data);
    case "mouse":
    case "key":
      return isObject(value.data);
    default:
      return false;
  }
}

function validEvents(events: Array<unknown>): events is Array<BrowserInput> {
  return events.every(input);
}

export function readBatch(text: string): Batch {
  const value: unknown = JSON.parse(text);
  if (
    !isObject(value) ||
    typeof value.seq !== "number" ||
    !size(value.size) ||
    !Array.isArray(value.events) ||
    value.events.length > 128 ||
    !validEvents(value.events)
  ) {
    throw new Error("Invalid input batch");
  }
  return { seq: value.seq, size: value.size, events: value.events };
}

export interface Frame {
  data: string;
  metadata: { deviceWidth: number; deviceHeight: number };
  sessionId: number;
}

export type BrowserEvent = NonNullable<ReturnType<typeof readEvent>>;

const optionalText = (v: unknown) => v === undefined || typeof v === "string";

function readEvent(method: string, value: unknown) {
  const p = isObject(value) ? value : {};
  switch (method) {
    case "Inspector.targetCrashed":
    case "Inspector.detached":
    case "Page.javascriptDialogOpening":
    case "Page.loadEventFired":
      return { method, params: undefined } as const;
    case "Target.detachedFromTarget":
      if (typeof p.sessionId === "string") {
        return { method, params: { sessionId: p.sessionId } } as const;
      }
      break;
    case "Target.targetCreated": {
      const t = p.targetInfo;
      if (isObject(t) && typeof t.type === "string" && typeof t.targetId === "string") {
        return { method, params: { targetInfo: { type: t.type, targetId: t.targetId } } } as const;
      }
      break;
    }
    case "Fetch.authRequired":
      if (typeof p.requestId === "string") {
        return { method, params: { requestId: p.requestId } } as const;
      }
      break;
    case "Fetch.requestPaused": {
      const { requestId, request, resourceType, frameId } = p;
      if (
        typeof requestId === "string" &&
        isObject(request) &&
        typeof request.url === "string" &&
        typeof resourceType === "string" &&
        typeof frameId === "string"
      ) {
        return { method, params: { requestId, request: { url: request.url }, resourceType, frameId } } as const;
      }
      break;
    }
    case "Page.frameNavigated": {
      if (isObject(p.frame)) {
        const { id, url, parentId, urlFragment, unreachableUrl } = p.frame;
        if (
          typeof id === "string" &&
          typeof url === "string" &&
          optionalText(parentId) &&
          optionalText(urlFragment) &&
          optionalText(unreachableUrl)
        ) {
          return { method, params: { frame: { id, url, parentId, urlFragment, unreachableUrl } } } as const;
        }
      }
      break;
    }
    case "Page.navigatedWithinDocument": {
      const { frameId, url } = p;
      if (typeof frameId === "string" && typeof url === "string") {
        return { method, params: { frameId, url } } as const;
      }
      break;
    }
    case "Page.screencastFrame": {
      const { data, metadata, sessionId } = p;
      if (
        typeof data === "string" &&
        typeof sessionId === "number" &&
        isObject(metadata) &&
        typeof metadata.deviceWidth === "number" &&
        typeof metadata.deviceHeight === "number"
      ) {
        return {
          method,
          params: {
            data,
            sessionId,
            metadata: { deviceWidth: metadata.deviceWidth, deviceHeight: metadata.deviceHeight },
          },
        } as const;
      }
      break;
    }
    default:
      return;
  }
  throw new Error("Invalid browser notification");
}

export function readMessage(text: string) {
  const value: unknown = JSON.parse(text);
  if (isObject(value)) {
    if (typeof value.id === "number") {
      return { id: value.id, error: value.error, result: value.result };
    }
    if (typeof value.method === "string" && optionalText(value.sessionId)) {
      const event = readEvent(value.method, value.params);
      return event && { event, sessionId: value.sessionId };
    }
  }
  throw new Error("Invalid browser message");
}

export interface Results {
  "Target.createBrowserContext": { browserContextId: string };
  "Target.createTarget": { targetId: string };
  "Target.attachToTarget": { sessionId: string };
  "Page.captureScreenshot": { data: string };
  "Page.getNavigationHistory": { entries: Array<{ id: number; url: string }>; currentIndex: number };
}
export type Result = Results[keyof Results];

function historyEntry(entry: unknown): entry is { id: number; url: string } {
  return isObject(entry) && typeof entry.id === "number" && typeof entry.url === "string";
}

export function resultFor(method: string, value: unknown): Result | undefined {
  const result = isObject(value) ? value : {};
  switch (method) {
    case "Target.createBrowserContext":
      if (typeof result.browserContextId === "string") {
        return { browserContextId: result.browserContextId };
      }
      break;
    case "Target.createTarget":
      if (typeof result.targetId === "string") {
        return { targetId: result.targetId };
      }
      break;
    case "Target.attachToTarget":
      if (typeof result.sessionId === "string") {
        return { sessionId: result.sessionId };
      }
      break;
    case "Page.captureScreenshot":
      if (typeof result.data === "string") {
        return { data: result.data };
      }
      break;
    case "Page.getNavigationHistory":
      if (
        Array.isArray(result.entries) &&
        result.entries.every(historyEntry) &&
        typeof result.currentIndex === "number"
      ) {
        return { entries: result.entries, currentIndex: result.currentIndex };
      }
      break;
    default:
      return;
  }
  throw new Error("Invalid browser reply");
}
