package com.bukutsu.glaciereq.dev

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class OnlineSearchTest {
    @Test fun fuzzyMatchExamples() {
        assertTrue(fuzzyMatch("hd600", "HD 600 S"))
        assertFalse(fuzzyMatch("hd 600", "HD 650"))
        assertTrue(fuzzyMatch("akg702", "AKG K 702"))
        assertTrue(fuzzyMatch("dt990", "Beyerdynamic DT 990 PRO"))
        assertTrue(fuzzyMatch("", "anything"))
    }

    private fun device(brand: String, name: String, source: String) =
        OnlineDevice("$source::$brand $name", brand, name, null, source, null)

    @Test fun rankingAndOwnerFilter() {
        val devices = listOf(
            device("Sennheiser", "HD 600", "SquigLink"),
            device("Sennheiser", "HD 650", "SquigLink"),
            device("Beyerdynamic", "DT 990 PRO", "AutoEq"),
        )
        val (first, total, owners) = findOnlineMeasurements(devices, "hd 600")
        assertEquals(1, total)
        assertEquals(listOf("HD 600"), first.map { it.name })
        assertEquals(listOf("SquigLink"), owners)

        val (all, totalAll, _) = findOnlineMeasurements(devices, "sennheiser")
        assertEquals(2, totalAll)
        assertEquals(2, all.size)

        val (filtered, totalFiltered, _) = findOnlineMeasurements(devices, "sennheiser", "AutoEq")
        assertEquals(0, totalFiltered)
        assertTrue(filtered.isEmpty())

        val (blank, blankTotal, blankOwners) = findOnlineMeasurements(devices, "")
        assertEquals(devices.size, blankTotal)
        assertEquals(devices.map { it.id }.toSet(), blank.map { it.id }.toSet())
        assertEquals(listOf("AutoEq", "SquigLink"), blankOwners)
    }

    @Test fun ownerIsSearchableByQuery() {
        val devices = listOf(
            device("Sennheiser", "HD 600", "SquigLink"),
            device("Beyerdynamic", "DT 990 PRO", "AutoEq"),
        )
        // A query matching only the owner still finds the measurement.
        val (byOwner, totalByOwner, owners) = findOnlineMeasurements(devices, "autoeq")
        assertEquals(1, totalByOwner)
        assertEquals(listOf("DT 990 PRO"), byOwner.map { it.name })
        assertEquals(listOf("AutoEq"), owners)

        // Tokens split across name and owner match via the combined string.
        val (both, totalBoth, _) = findOnlineMeasurements(devices, "sennheiser squiglink")
        assertEquals(1, totalBoth)
        assertEquals(listOf("HD 600"), both.map { it.name })

        // The owners list is built before the owner filter narrows results.
        val (filtered, totalFiltered, allOwners) =
            findOnlineMeasurements(devices, "sennheiser", "SquigLink")
        assertEquals(1, totalFiltered)
        assertEquals(listOf("SquigLink"), allOwners)
        val (_, _, ownersForAutoEq) = findOnlineMeasurements(devices, "autoeq", "SquigLink")
        assertEquals(listOf("AutoEq"), ownersForAutoEq)
    }

    @Test fun rankingIdenticalCopiesShareRank() {
        val frequencies = listOf(20.0, 100.0, 500.0, 1000.0, 4000.0, 8000.0, 16000.0)
        val flat = List(7) { 0.0 }
        val curves = mapOf(
            "Rig::Brand Model X" to flat,
            "Other::Brand Model X" to flat,
            "Src3::Brand Model X" to List(7) { 0.1 },
            "Src4::Brand Model X" to List(7) { 0.2 },
            "Src5::Brand Model X" to listOf(10.0, 10.0, 0.0, 0.0, 0.0, 0.0, 10.0),
            "Src6::Brand Model X" to List(7) { 0.15 },
            "Rig::Other Tiny" to flat,
            "Rig::Other Tiny 2" to flat,
        )
        val quality = rankMeasurements(frequencies, curves)
        assertEquals(1, quality["Rig::Brand Model X"]?.rank)
        assertEquals(1, quality["Other::Brand Model X"]?.rank)
        assertEquals(5, quality["Rig::Brand Model X"]?.of)
        assertTrue(quality.getValue("Rig::Brand Model X").confident)
        assertNull(quality["Rig::Other Tiny"])
    }

    @Test fun parseDatabaseBuildsIndex() {
        val database = JSONObject()
            .put(
                "meta",
                JSONObject().put("frequencies", JSONArray(listOf(20, 1000, 20000))),
            )
            .put(
                "curves",
                JSONObject()
                    .put(
                        "Src::Brand Model",
                        JSONObject().put("d", JSONArray(listOf(0, 1, 2))).put("p", 199.0),
                    )
                    .put(
                        "Src2::Solo",
                        JSONObject().put("d", JSONArray(listOf(0, 0, 0))).put("p", JSONObject.NULL),
                    ),
            )
        val devices = parseOnlineDatabase(database)
        assertEquals(2, devices.size)
        val first = devices.first()
        assertEquals("Brand", first.brand)
        assertEquals("Model", first.name)
        assertEquals(199.0, first.price!!, 0.001)
        assertEquals("Src", first.source)
        val second = devices[1]
        assertEquals("Src2", second.brand)
        assertNull(second.price)
    }

    @Test fun databaseValidationKeepsOnlyUsableMeasurements() {
        val database = JSONObject()
            .put("meta", JSONObject().put("frequencies", JSONArray(listOf(20, 100, 1000, 20000))))
            .put(
                "curves",
                JSONObject()
                    .put("Good::Brand Good", JSONObject().put("d", JSONArray(listOf(0, 1, 2, 3))))
                    .put("Short::Brand Short", JSONObject().put("d", JSONArray(listOf(0, 1))))
                    .put("NoSeparator", JSONObject().put("d", JSONArray(listOf(0, 1, 2, 3))))
                    .put("Bad::Brand Bad", JSONObject().put("d", JSONArray(listOf(0, "x", 2, 3)))),
            )
        val devices = parseOnlineDatabase(database)
        assertEquals(listOf("Good::Brand Good"), devices.map { it.id })
    }

    @Test(expected = IllegalArgumentException::class)
    fun databaseRejectsAnUnusableFrequencyAxis() {
        val database = JSONObject()
            .put("meta", JSONObject().put("frequencies", JSONArray(listOf(1000, 100))))
            .put("curves", JSONObject())
        parseOnlineDatabase(database)
    }
}
