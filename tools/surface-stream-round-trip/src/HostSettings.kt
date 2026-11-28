// SPDX-License-Identifier: GPL-3.0-only
package org.lavashell.surfacestream

import org.json.JSONObject

internal data class HostSettings(
    val slopDp: Double,
    val longPressMillis: Long,
    val doubleTapMillis: Long,
    val playbackRate: Double,
    val sampledColors: List<Int>,
) {
    constructor(
        slopDp: Double,
        longPressMillis: Long,
        doubleTapMillis: Long,
        playbackRate: Double,
        sampledColors: IntArray,
    ) : this(slopDp, longPressMillis, doubleTapMillis, playbackRate, sampledColors.toList())

    fun toJson() = JSONObject(
        mapOf(
            "slopDp" to slopDp,
            "longPressMillis" to longPressMillis,
            "doubleTapMillis" to doubleTapMillis,
            "playbackRate" to playbackRate.toString(),
            "sampledColors" to sampledColors.map { it.toHexColor() },
        ),
    )
}

internal data class HostSettingsEvidence(val expected: HostSettings, val read: HostSettings) : Evidence {
    override fun toJson() = JSONObject(mapOf("expected" to expected.toJson(), "read" to read.toJson()))
}
