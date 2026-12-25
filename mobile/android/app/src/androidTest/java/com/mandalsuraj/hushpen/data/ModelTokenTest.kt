package com.mandalsuraj.hushpen.data

import android.content.Context
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

/** With the real Android Keystore, which the unit tests do not have. */
@RunWith(AndroidJUnit4::class)
class ModelTokenTest {
    @Test fun theTokenIsEncryptedAndComesBack() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val preferences = context.getSharedPreferences("token-test", Context.MODE_PRIVATE)
        try {
            assertTrue(OnlineStore(preferences).writeModelToken("hf_test"))
            assertFalse("hf_test" in preferences.all.toString())
            assertEquals("hf_test", OnlineStore(preferences).modelToken())
            assertTrue(OnlineStore(preferences).writeModelToken("hf_other"))
            assertEquals("hf_other", OnlineStore(preferences).modelToken())
        } finally {
            context.deleteSharedPreferences("token-test")
        }
    }
}
