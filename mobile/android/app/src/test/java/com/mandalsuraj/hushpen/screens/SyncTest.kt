package com.mandalsuraj.hushpen.screens

import com.mandalsuraj.hushpen.core.SyncPhase
import com.mandalsuraj.hushpen.core.SyncStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SyncTest {
    @Test fun syncActionsFollowTheCurrentStatus() {
        fun title(phase: SyncPhase, retry: Boolean = false) = SyncStatus(phase, "", retry, null).actionTitle
        assertNull(title(SyncPhase.OFF))
        assertNull(title(SyncPhase.RUNNING))
        assertEquals("Sync Now", title(SyncPhase.READY))
        assertEquals("Sync Now", title(SyncPhase.SYNCED))
        assertEquals("Retry", title(SyncPhase.PARTIAL, true))
        assertEquals("Retry", title(SyncPhase.OFFLINE, true))
    }
}
