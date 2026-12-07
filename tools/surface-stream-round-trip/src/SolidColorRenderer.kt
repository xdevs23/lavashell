// SPDX-License-Identifier: GPL-3.0-only
package org.lavashell.surfacestream

import android.graphics.HardwareRenderer
import android.graphics.RenderNode
import android.view.Surface

@JvmInline
internal value class FrameSync(val flags: Int) {
    val queued
        get() = flags == HardwareRenderer.SYNC_OK
}

internal class SolidColorRenderer(surface: Surface, private val size: PixelSize) : AutoCloseable {
    private val frame = RenderNode("lavashell-round-trip").apply { setPosition(0, 0, size.width, size.height) }
    private val renderer = HardwareRenderer().apply {
        setContentRoot(frame)
        setSurface(surface)
    }

    fun queueFrame(color: Int): FrameSync {
        frame.beginRecording(size.width, size.height).drawColor(color)
        frame.endRecording()
        return FrameSync(renderer.createRenderRequest().setWaitForPresent(true).syncAndDraw())
    }

    override fun close() = renderer.destroy()
}
