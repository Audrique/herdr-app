import { raised } from "../model.js";
import type { Config, Field, Model } from "../model.js";
import { isGroup, groupAt, DEFAULTS } from "./composition.js";
import { keyLabel } from "../shared/whistle/keys.js";
import { declaredKeys, KEYNAV } from "../focus/fields.js";
import { actionFor } from "./preferences.js";

export function fieldKeys(config: Config, field: Field | null, platform: string | null) {
  const declared = field?.kind === KEYNAV ? declaredKeys(field, config.own, platform).keys : {};
  // Review can claim a shipped default such as r. A personal binding or explicit unbind still wins.
  const available = (key: string, review = false) => {
    const binding = config.map[key];
    return (
      !config.disabledActions.includes(key) &&
      !config.own[key] &&
      !declared[key] &&
      (!binding || (review && !isGroup(binding) && binding.source === DEFAULTS))
    );
  };
  const bound = (action: string) =>
    (config.keys[action] ?? []).filter((k) => config.own[k] === action && !config.map[k]);
  function press(key: string, prefix: Array<string> | null) {
    const { sequence, act } = resolve(config, prefix, key, declared);
    const action = !prefix && available(key) ? actionFor(config.bindings.actions, key) : undefined;
    const review = !prefix && available(key, true) ? actionFor(config.bindings.review, key) : undefined;
    return { sequence, act, action, review };
  }
  return { declared, available, bound, press };
}

// Inside a group only cancel and the group's own bindings participate.
function resolve(config: Config, sequence: Array<string> | null, name: string, declared: Record<string, string>) {
  const own = config.own[name] ?? null;
  if (sequence && own === "cancel") {
    return { sequence: null, act: { show: true } };
  }
  if (!sequence && declared[name] !== undefined) {
    return { sequence: null, act: { declared: declared[name] } };
  }
  const v = (groupAt(config.map, sequence)?.map ?? {})[name];
  if (isGroup(v)) {
    return { sequence: [...(sequence ?? []), name], act: { show: true } };
  }
  if (v) {
    return { sequence: null, act: { run: v } };
  }
  if (sequence) {
    return { sequence: null, act: { flash: `${[...sequence, name].map(keyLabel).join(" ")} is not mapped` } };
  }
  return { sequence: null, act: own ? { own } : null };
}

export type Stroke = ReturnType<ReturnType<typeof fieldKeys>["press"]>;

const keysText = (keys: Array<string>) => keys.map(keyLabel).join(" ");

export const sequenceStarted = (keys: Array<string>, mappingGroup: string | null | undefined) => ({
  kind: "sequence-started",
  keys: [...keys],
  mappingGroup,
  text: `${keysText(keys)}: ${mappingGroup ?? "group"}`,
});

export function sequenceEnd(model: Model, by: "ran" | "unmapped" | "left" = "left") {
  const keys = model.sequence;
  if (!keys?.length) {
    return model;
  }
  return raised(
    { ...model, sequence: null, menuTarget: null },
    {
      kind: "sequence-ended",
      keys: [...keys],
      by,
      text: `${keysText(keys)}: ${by}`,
    },
  );
}
