package com.mandalsuraj.hushpen.screens

import androidx.lifecycle.ViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** The steps of the first launch, in their order. */
enum class SetupStep { Microphone, TurnOn, Switch, Model, TryIt }

/** Try It is always reachable, even if a restored list of skipped steps includes it. */
internal fun nextStep(setup: OnboardingState, modelReady: Boolean, modelLoading: Boolean, skipped: Set<SetupStep>): SetupStep = when {
    !setup.microphoneGranted && SetupStep.Microphone !in skipped -> SetupStep.Microphone
    !setup.keyboardEnabled && SetupStep.TurnOn !in skipped -> SetupStep.TurnOn
    setup.keyboardEnabled && !setup.keyboardSelected && SetupStep.Switch !in skipped -> SetupStep.Switch
    !modelReady && !modelLoading && SetupStep.Model !in skipped -> SetupStep.Model
    else -> SetupStep.TryIt
}

data class OnboardingState(val microphoneGranted: Boolean = false, val keyboardEnabled: Boolean = false, val keyboardSelected: Boolean = false) {
    val complete get() = microphoneGranted && keyboardEnabled && keyboardSelected
}

class OnboardingViewModel : ViewModel() {
    private val mutableState = MutableStateFlow(OnboardingState())
    val state: StateFlow<OnboardingState> = mutableState

    fun update(microphoneGranted: Boolean, keyboardEnabled: Boolean, keyboardSelected: Boolean) {
        mutableState.value = OnboardingState(microphoneGranted, keyboardEnabled, keyboardSelected)
    }
}
