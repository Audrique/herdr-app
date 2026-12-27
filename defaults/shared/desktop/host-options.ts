import { closeOverlay, props, shared } from "herdr";
import { bindOptions } from "./options.js";

export const { blockOptions, textOption, dismiss } = bindOptions({ props, closeOverlay });

export const herdEnabled = () => Boolean(shared("herd.enabled"));
