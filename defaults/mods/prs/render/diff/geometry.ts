import { settings } from "herdr";

export const patchHeight = () => Math.ceil(Math.max(12, settings().font_size - 1) * 1.8);
