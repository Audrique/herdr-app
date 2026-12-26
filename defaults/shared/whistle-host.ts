import { props } from "herdr";
import { isObject } from "./json.js";

export function blockOptions() {
  const value: unknown = props();
  return isObject(value) ? value : {};
}
