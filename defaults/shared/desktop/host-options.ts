import { closeOverlay, props } from "herdr";
import { bindOptions } from "./options.js";

export const { blockOptions, textOption, dismiss } = bindOptions({ props, closeOverlay });
