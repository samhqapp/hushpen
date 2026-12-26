//! Reads the text field a paste went into over UI Automation, to learn a word the user fixes
//! there. Nothing is written, and an app that does not show its text gives nothing.

use super::{focus, same_target, with_focused};
use crate::insert::{FieldWatch, Target};
use hushpen_core::insert::is_terminal;
use hushpen_core::learn::MAX_FIELD_CHARS;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Ole::SafeArrayDestroy;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationValuePattern,
    UIA_TextPatternId, UIA_ValuePatternId,
};

struct Watched {
    target: Target,
    /// The runtime id of the field. An element itself is bound to the COM setup of its thread,
    /// and each read may run on another one.
    field: Vec<i32>,
}

pub(super) fn watch(target: &Target) -> Option<Box<dyn FieldWatch>> {
    if is_terminal(&target.classes) || !same_target(target, &focus()) {
        return None;
    }
    let field = with_focused(|automation, element| {
        text(element)?;
        runtime_id(automation, element)
    })?;
    Some(Box::new(Watched {
        target: target.clone(),
        field,
    }))
}

impl FieldWatch for Watched {
    fn read(&self) -> Option<String> {
        if !same_target(&self.target, &focus()) {
            return None;
        }
        with_focused(|automation, element| {
            (runtime_id(automation, element)? == self.field)
                .then(|| text(element))
                .flatten()
        })
    }
}

/// The text of a field that can be edited. `None` for a password field and a read-only one.
fn text(element: &IUIAutomationElement) -> Option<String> {
    // SAFETY: `with_focused` keeps COM initialized while the interfaces are used.
    unsafe {
        if element.CurrentIsPassword().ok()?.as_bool() {
            return None;
        }
        let value: Option<IUIAutomationValuePattern> =
            element.GetCurrentPatternAs(UIA_ValuePatternId).ok();
        if let Some(value) = &value
            && value.CurrentIsReadOnly().ok()?.as_bool()
        {
            return None;
        }
        let pattern: windows::core::Result<IUIAutomationTextPattern> =
            element.GetCurrentPatternAs(UIA_TextPatternId);
        let text = match pattern {
            // One more than the limit, so a longer text is seen as too long and not cut.
            Ok(pattern) => pattern
                .DocumentRange()
                .ok()?
                .GetText(i32::try_from(MAX_FIELD_CHARS).ok()? + 1)
                .ok()?,
            Err(_) => value?.CurrentValue().ok()?,
        };
        Some(plain_lines(&text.to_string()))
    }
}

/// Rich text fields end a line with a carriage return, and the pasted text has line feeds.
fn plain_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn runtime_id(automation: &IUIAutomation, element: &IUIAutomationElement) -> Option<Vec<i32>> {
    // SAFETY: The array of the element is copied out, and it and the native copy are each freed
    // once with the function their owner names.
    unsafe {
        let array = element.GetRuntimeId().ok()?;
        let mut numbers = std::ptr::null_mut();
        let count = automation.IntSafeArrayToNativeArray(array, &mut numbers);
        let _ = SafeArrayDestroy(array);
        let count = usize::try_from(count.ok()?).ok()?;
        if numbers.is_null() {
            return None;
        }
        let id = std::slice::from_raw_parts(numbers, count).to_vec();
        CoTaskMemFree(Some(numbers.cast()));
        (!id.is_empty()).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::plain_lines;

    #[test]
    fn every_line_end_becomes_a_line_feed() {
        assert_eq!(
            plain_lines("one\r\ntwo\rthree\nfour"),
            "one\ntwo\nthree\nfour"
        );
    }
}
