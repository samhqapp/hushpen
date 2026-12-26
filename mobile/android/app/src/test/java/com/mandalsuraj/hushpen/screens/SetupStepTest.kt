package com.mandalsuraj.hushpen.screens

import org.junit.Assert.assertEquals
import org.junit.Test

class SetupStepTest {
    private fun step(microphone: Boolean = false, enabled: Boolean = false, selected: Boolean = false, ready: Boolean = false, loading: Boolean = false, vararg skipped: SetupStep) =
        nextStep(OnboardingState(microphone, enabled, selected), ready, loading, skipped.toSet())

    @Test fun eachStepComesOnceAndWhatIsDoneIsLeftOut() {
        assertEquals(SetupStep.Microphone, step())
        assertEquals(SetupStep.TurnOn, step(microphone = true))
        assertEquals(SetupStep.Switch, step(microphone = true, enabled = true))
        assertEquals(SetupStep.Model, step(microphone = true, enabled = true, selected = true))
        assertEquals(SetupStep.TryIt, step(microphone = true, enabled = true, selected = true, ready = true))
    }

    @Test fun aModelOnItsWayHoldsNobodyUp() {
        assertEquals(SetupStep.TryIt, step(microphone = true, enabled = true, selected = true, loading = true))
    }

    @Test fun aLateSkipCannotRemoveTheLastStep() {
        assertEquals(SetupStep.TryIt, nextStep(OnboardingState(), false, false, SetupStep.entries.toSet()))
        assertEquals(SetupStep.Model, step(true, true, true, false, false, SetupStep.TryIt))
    }

    @Test fun aKeyboardThatStaysOffIsNotSwitchedTo() {
        assertEquals(SetupStep.Model, step(true, false, false, false, false, SetupStep.TurnOn))
    }

    @Test fun someoneWhoComesBackFromAndroidSettingsGoesOnWhereTheyWere() {
        assertEquals(SetupStep.Microphone, step(enabled = true, selected = true, ready = true))
        assertEquals(SetupStep.TryIt, step(false, true, true, true, false, SetupStep.Microphone))
    }
}
