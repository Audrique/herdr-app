//! Keep a style's native setter, accepted value and editor documentation together.
use super::values;
use crate::runtime::{error::Result, value::Bridged};
use gpui::{StyleRefinement, Styled};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Argument {
    String,
    Length,
    DefiniteLength,
    AbsoluteLength,
    Color,
    Number,
}

#[derive(Debug)]
pub(crate) struct Parameter {
    pub(crate) name: &'static str,
    pub(crate) documentation: &'static str,
    pub(crate) argument: Argument,
    bind: fn(&Bridged, Option<&mut StyleRefinement>) -> Result<()>,
}

impl Parameter {
    pub(crate) fn validate(&self, value: &Bridged) -> Result<()> {
        (self.bind)(value, None)
    }

    pub(crate) fn apply(&self, value: &Bridged, style: &mut StyleRefinement) -> Result<()> {
        (self.bind)(value, Some(style))
    }
}

// Validation runs at the script call site. Replay uses the current zoom and
// leaves the existing refinement intact if conversion fails.
macro_rules! parameters {
    ($($parser:ident: $kind:ident { $($method:ident => $doc:literal,)+ })+) => {
        pub(crate) static PARAMETERS: &[Parameter] = &[
            $( $( Parameter {
                name: stringify!($method),
                documentation: $doc,
                argument: Argument::$kind,
                bind: |input,style| {
                    let value = values::$parser(input,stringify!($method))?;
                    if let Some(style) = style {
                        *style = std::mem::take(style).$method(value);
                    }
                    Ok(())
                },
            }, )+ )+
        ];
    };
}

parameters! {
    length: Length {
        w => "Sets the width.",
        h => "Sets the height.",
        size => "Sets the width and the height together.",
        min_w => "Sets the minimum width.",
        min_h => "Sets the minimum height.",
        min_size => "Sets the minimum width and height together.",
        max_w => "Sets the maximum width.",
        max_h => "Sets the maximum height.",
        max_size => "Sets the maximum width and height together.",
    }
    definite: DefiniteLength {
        p => "Sets the padding on all four sides.",
        px => "Sets the padding on the left and right.",
        py => "Sets the padding on the top and bottom.",
        pt => "Sets the padding on the top.",
        pb => "Sets the padding on the bottom.",
        pl => "Sets the padding on the left.",
        pr => "Sets the padding on the right.",
    }
    length: Length {
        m => "Sets the margin on all four sides.",
        mx => "Sets the margin on the left and right.",
        my => "Sets the margin on the top and bottom.",
        mt => "Sets the margin on the top.",
        mb => "Sets the margin on the bottom.",
        ml => "Sets the margin on the left.",
        mr => "Sets the margin on the right.",
        inset => "Sets all four offsets of a positioned element.",
        top => "Sets the top offset of a positioned element.",
        bottom => "Sets the bottom offset of a positioned element.",
        left => "Sets the left offset of a positioned element.",
        right => "Sets the right offset of a positioned element.",
    }
    definite: DefiniteLength {
        gap => "Sets the gap between children on both axes.",
        gap_x => "Sets the gap between children along the main axis.",
        gap_y => "Sets the gap between children along the cross axis.",
    }
    number: Number {
        flex_grow => "Sets how much of the free space this child takes.",
        flex_shrink => "Sets how readily this child gives space back.",
    }
    length: Length {
        flex_basis => "Sets the size this child starts from before growing or shrinking.",
    }
    color: Color {
        bg => "Sets the background colour.",
        text_color => "Sets the text colour, which children inherit.",
        text_bg => "Sets the background painted behind the text itself.",
    }
    absolute: AbsoluteLength {
        text_size => "Sets the font size.",
    }
    font_family: String {
        font_family => "Sets the font family.",
    }
    font_weight: Number {
        font_weight => "Sets the font weight to a number between 100 and 900.",
    }
    line_height: DefiniteLength {
        line_height => "Sets the line height. A bare number is a multiplier (`1.45`), not pixels; a string is a length.",
    }
    number: Number {
        opacity => "Sets the opacity of the element and everything in it, from 0 to 1.",
    }
    absolute: AbsoluteLength {
        border => "Sets the border width on all four sides. Draws nothing without a colour.",
        border_t => "Sets the border width on the top.",
        border_b => "Sets the border width on the bottom.",
        border_l => "Sets the border width on the left.",
        border_r => "Sets the border width on the right.",
        border_x => "Sets the border width on the left and right.",
        border_y => "Sets the border width on the top and bottom.",
    }
    color: Color {
        border_color => "Sets the border colour. Draws nothing without a width.",
    }
    absolute: AbsoluteLength {
        rounded => "Sets the corner radius on all four corners.",
        rounded_t => "Sets the corner radius on the two top corners.",
        rounded_b => "Sets the corner radius on the two bottom corners.",
        rounded_l => "Sets the corner radius on the two left corners.",
        rounded_r => "Sets the corner radius on the two right corners.",
        rounded_tl => "Sets the corner radius on the top-left corner.",
        rounded_tr => "Sets the corner radius on the top-right corner.",
        rounded_bl => "Sets the corner radius on the bottom-left corner.",
        rounded_br => "Sets the corner radius on the bottom-right corner.",
    }
}
