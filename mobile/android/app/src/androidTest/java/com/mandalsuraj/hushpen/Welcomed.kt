package com.mandalsuraj.hushpen

import androidx.test.core.app.ApplicationProvider

/** Tests of the pages start past the first launch, which a new install would show them. */
fun skipTheFirstLaunch() { ApplicationProvider.getApplicationContext<PhoneApplication>().repository.welcomed = true }
