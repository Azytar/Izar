//! Cursor-blink timer policy.
//!
//! The blink `timerfd` exists only to animate a cursor that can change pixels.
//! Once `blink_timeout_ms` has elapsed without typing, the cursor is held
//! steady, so keeping a periodic timer armed would wake the process forever
//! for no visual effect. This module decides the interval and is unit-tested
//! independently from the event loop.

/// Everything the decision depends on, captured once per event-loop pass.
#[derive(Clone, Copy, Debug)]
pub struct BlinkInputs {
    /// `cursor.blink` from the configuration.
    pub blink_enabled: bool,
    /// DEC private mode 12 (`cursor_blink`), set by the application.
    pub cursor_blink_mode: bool,
    /// DEC private mode 25 (`cursor_visible`).
    pub cursor_visible: bool,
    /// The viewport is showing the live screen (`viewport_offset == 0`).
    pub viewport_at_bottom: bool,
    /// The window has logical focus.
    pub focused: bool,
    /// `cursor.blink_timeout_ms`; `0` means "keep blinking forever".
    pub blink_timeout_ms: u64,
    /// Milliseconds since the last typing/input activity.
    pub idle_ms: u128,
    /// `cursor.blink_interval_ms`.
    pub interval_ms: u64,
}

/// Returns the blink interval to arm, or `0` to disarm the timer.
///
/// Before the timeout the cursor animates and the timer is armed. At or after
/// the timeout the cursor is steady, so the timer is disarmed until the next
/// input activity resets `idle_ms`. A zero timeout keeps the animation armed.
pub fn interval_ms(input: &BlinkInputs) -> u64 {
    let can_change_pixels = input.blink_enabled
        && input.cursor_blink_mode
        && input.cursor_visible
        && input.viewport_at_bottom
        && input.focused;
    let still_animating =
        input.blink_timeout_ms == 0 || input.idle_ms < u128::from(input.blink_timeout_ms);
    if can_change_pixels && still_animating {
        input.interval_ms
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANIMATING: BlinkInputs = BlinkInputs {
        blink_enabled: true,
        cursor_blink_mode: true,
        cursor_visible: true,
        viewport_at_bottom: true,
        focused: true,
        blink_timeout_ms: 5_000,
        idle_ms: 0,
        interval_ms: 500,
    };

    #[test]
    fn animates_before_the_timeout_and_disarms_at_it() {
        assert_eq!(interval_ms(&ANIMATING), 500);
        let just_before = BlinkInputs {
            idle_ms: 4_999,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&just_before), 500);
        let at_timeout = BlinkInputs {
            idle_ms: 5_000,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&at_timeout), 0);
        let long_idle = BlinkInputs {
            idle_ms: 600_000,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&long_idle), 0, "no timer after the timeout");
    }

    #[test]
    fn typing_reactivates_the_animation() {
        let idle = BlinkInputs {
            idle_ms: 10_000,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&idle), 0);
        let after_typing = BlinkInputs {
            idle_ms: 0,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&after_typing), 500);
    }

    #[test]
    fn zero_timeout_keeps_blinking() {
        let forever = BlinkInputs {
            blink_timeout_ms: 0,
            idle_ms: u128::MAX,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&forever), 500);
    }

    #[test]
    fn conditions_that_cannot_change_pixels_disarm() {
        for hidden in [
            BlinkInputs {
                blink_enabled: false,
                ..ANIMATING
            },
            BlinkInputs {
                cursor_blink_mode: false,
                ..ANIMATING
            },
            BlinkInputs {
                cursor_visible: false,
                ..ANIMATING
            },
            BlinkInputs {
                viewport_at_bottom: false,
                ..ANIMATING
            },
            BlinkInputs {
                focused: false,
                ..ANIMATING
            },
        ] {
            assert_eq!(interval_ms(&hidden), 0);
        }
    }

    #[test]
    fn focus_and_config_changes_are_reconciled_immediately() {
        // Losing focus disarms; regaining it before the timeout re-arms.
        let unfocused = BlinkInputs {
            focused: false,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&unfocused), 0);
        assert_eq!(interval_ms(&ANIMATING), 500);
        // A configuration reload with a different interval is honoured.
        let reloaded = BlinkInputs {
            interval_ms: 250,
            ..ANIMATING
        };
        assert_eq!(interval_ms(&reloaded), 250);
    }
}
