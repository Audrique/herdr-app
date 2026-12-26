import type { Color } from "gpui-kit";
import type { Program } from "herdr";
import { svg, image } from "gpui-kit";

export function programIcon(program: Program | undefined, size: number, ink: Color) {
  if (!program?.icon) {
    return null;
  }
  return program.tint
    ? svg(program.icon).size(size).flex_none().text_color(ink)
    : image(program.icon).size(size).flex_none();
}
