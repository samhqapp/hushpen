package com.mandalsuraj.hushpen

import org.junit.Assert.assertEquals
import org.junit.Test

class PhoneApplicationTest {
    /** The "Features" lines of a Cortex-A53 and of a Cortex-A78 with Cortex-A55 beside it. */
    private val old = "fp asimd evtstrm aes pmull sha1 sha2 crc32"
    private val new = "fp asimd evtstrm aes pmull sha1 sha2 crc32 atomics fphp asimdhp cpuid asimdrdm lrcpc dcpop asimddp"

    private fun cpuinfo(features: String) = sequenceOf("processor\t: 0", "BogoMIPS\t: 38.40", "Features\t: $features", "CPU architecture: 8")

    @Test fun onlyAChipWithEveryInstructionGetsTheFasterLibrary() {
        assertEquals("hushpen_mobile_arm82", coreFor(cpuinfo(new)))
        assertEquals("hushpen_mobile", coreFor(cpuinfo(old)))
        for (missing in listOf("atomics", "asimdhp", "asimddp")) {
            assertEquals(missing, "hushpen_mobile", coreFor(cpuinfo(new.split(' ').minus(missing).joinToString(" "))))
        }
    }

    @Test fun aChipThatSaysNothingGetsTheLibraryForAnyChip() {
        assertEquals("hushpen_mobile", coreFor(emptySequence()))
        assertEquals("An Intel tablet writes flags instead.", "hushpen_mobile", coreFor(sequenceOf("flags\t\t: fpu sse4_2 avx2")))
    }
}
