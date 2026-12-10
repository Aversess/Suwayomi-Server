package suwayomi.tachidesk.slicing

import java.awt.BasicStroke
import java.awt.Color
import java.awt.Font
import java.awt.Graphics2D
import java.awt.RenderingHints
import java.awt.image.BufferedImage
import kotlin.random.Random

/** Deterministic synthetic manga pages. No randomness leaks into assertions: every seed is fixed. */
object SyntheticPages {
    const val WIDTH = 1240

    /** Paper margin kept free of art so the page background is measurable, as in a real scan. */
    const val MARGIN = 40

    data class TextPage(
        val image: BufferedImage,
        val lines: List<IntRange>,
    )

    data class Bubble(
        val x: Int,
        val y: Int,
        val width: Int,
        val height: Int,
    ) {
        val rows: IntRange get() = y until (y + height)
    }

    fun blank(
        width: Int = WIDTH,
        height: Int,
    ): BufferedImage =
        BufferedImage(width, height, BufferedImage.TYPE_3BYTE_BGR).also { img ->
            draw(img) { g ->
                g.color = Color.WHITE
                g.fillRect(0, 0, width, height)
            }
        }

    /** Busy art everywhere with paper gutters painted on top. */
    fun panelPage(
        height: Int,
        gutters: List<IntRange>,
        width: Int = WIDTH,
        seed: Int = 11,
    ): BufferedImage {
        val img = blank(width, height)
        val random = Random(seed)
        draw(img) { g -> hatch(g, MARGIN, 0, width - 2 * MARGIN, height, random, blocks = 6) }
        draw(img) { g ->
            g.color = Color.WHITE
            gutters.forEach { g.fillRect(0, it.first, width, it.last - it.first + 1) }
        }
        return img
    }

    /** Dense hatching over every row: no gutter anywhere. */
    fun busyPage(
        height: Int,
        width: Int = WIDTH,
        seed: Int = 23,
    ): BufferedImage {
        val img = blank(width, height)
        val random = Random(seed)
        draw(img) { g -> hatch(g, 0, 0, width, height, random, blocks = 12) }
        return img
    }

    /** Real glyphs on paper; [lines] are the ink extents, which no cut may cross. */
    fun textPage(
        height: Int,
        lineTops: List<Int>,
        width: Int = WIDTH,
        fontSize: Int = 22,
    ): TextPage {
        val img = blank(width, height)
        val ranges = ArrayList<IntRange>(lineTops.size)
        draw(img) { g ->
            val font = Font("SansSerif", Font.BOLD, fontSize)
            g.font = font
            g.color = Color(20, 20, 20)
            val metrics = g.fontMetrics
            val text = "Wait - you knew about the letter? she said, and the rain had not stopped."
            for (top in lineTops) {
                val baseline = top + metrics.ascent
                g.drawString(text, 90, baseline)
                ranges += (baseline - metrics.ascent) until (baseline + metrics.descent + 2)
            }
        }
        return TextPage(img, ranges)
    }

    /** Speech bubbles on white bands, with busy art in the given bands. */
    fun bubblePage(
        height: Int,
        bubbles: List<Bubble>,
        artBands: List<IntRange>,
        width: Int = WIDTH,
        seed: Int = 31,
    ): BufferedImage {
        val img = blank(width, height)
        val random = Random(seed)
        draw(img) { g ->
            artBands.forEach { band ->
                hatch(g, MARGIN, band.first, width - 2 * MARGIN, band.last - band.first + 1, random, blocks = 2)
            }
        }
        draw(img) { g ->
            g.stroke = BasicStroke(5f)
            bubbles.forEach { bubble ->
                g.color = Color.WHITE
                g.fillOval(bubble.x, bubble.y, bubble.width, bubble.height)
                g.color = Color.BLACK
                g.drawOval(bubble.x, bubble.y, bubble.width, bubble.height)
                g.font = Font("SansSerif", Font.BOLD, 24)
                g.color = Color(15, 15, 15)
                val lines = listOf("You knew about", "the letter, and", "you said nothing.")
                val cx = bubble.x + bubble.width / 2
                val first = bubble.y + bubble.height / 2 - 40
                lines.forEachIndexed { i, line ->
                    val w = g.fontMetrics.stringWidth(line)
                    g.drawString(line, cx - w / 2, first + i * 30)
                }
            }
        }
        return img
    }

    /** Panels butted together with a solid border line instead of a paper gutter. */
    fun borderedPanelPage(
        height: Int,
        borders: List<Int>,
        thickness: Int = 6,
        width: Int = WIDTH,
        seed: Int = 61,
    ): BufferedImage {
        val img = blank(width, height)
        val random = Random(seed)
        draw(img) { g -> hatch(g, MARGIN, 0, width - 2 * MARGIN, height, random, blocks = 4) }
        draw(img) { g ->
            g.color = Color(10, 10, 10)
            borders.forEach { g.fillRect(0, it, width, thickness) }
        }
        return img
    }

    /** Near-black panels separated by dark gutters on a dark page. */
    fun darkPanelPage(
        height: Int,
        gutters: List<IntRange>,
        width: Int = WIDTH,
        seed: Int = 41,
    ): BufferedImage {
        val img = blank(width, height)
        val random = Random(seed)
        draw(img) { g ->
            g.color = Color(18, 18, 18)
            g.fillRect(0, 0, width, height)
            var y = 0
            while (y < height) {
                val skip = gutters.firstOrNull { y in it }
                if (skip != null) {
                    y = skip.last + 1
                    continue
                }
                val end = gutters.firstOrNull { it.first > y }?.first?.minus(1) ?: height - 1
                g.color = Color(70, 72, 78)
                g.fillRect(MARGIN, y, width - 2 * MARGIN, end - y + 1)
                g.color = Color(190, 190, 195)
                var x = MARGIN + 20
                while (x < width - MARGIN - 20) {
                    val len = 30 + random.nextInt(90)
                    g.fillRect(x, y + random.nextInt(maxOf(1, end - y - 6)), len, 4)
                    x += len + 20
                }
                y = end + 1
            }
        }
        return img
    }

    /** Busy art plus one flat saturated band that no cut may enter. */
    fun coloredBandPage(
        height: Int,
        gutters: List<IntRange>,
        band: IntRange,
        width: Int = WIDTH,
        seed: Int = 53,
    ): BufferedImage {
        val img = panelPage(height, gutters, width, seed)
        draw(img) { g ->
            g.color = Color(236, 28, 36)
            g.fillRect(MARGIN, band.first, width - 2 * MARGIN, band.last - band.first + 1)
            g.color = Color(255, 235, 120)
            for (i in band.first + 8 until band.last - 8 step 24) g.fillRect(MARGIN + 40, i, width - 2 * MARGIN - 80, 6)
        }
        return img
    }

    private fun hatch(
        g: Graphics2D,
        x: Int,
        y: Int,
        width: Int,
        height: Int,
        random: Random,
        blocks: Int,
    ) {
        g.color = Color(246, 246, 244)
        g.fillRect(x, y, width, height)
        g.color = Color(52, 52, 52)
        g.stroke = BasicStroke(2f)
        var offset = x - height
        while (offset < x + width) {
            g.drawLine(offset, y + height, offset + height, y)
            offset += 9
        }
        val palette = listOf(Color(198, 116, 88), Color(44, 60, 110), Color(90, 140, 70), Color(120, 90, 160))
        repeat(blocks) {
            val w = 120 + random.nextInt(240)
            val h = 80 + random.nextInt(220)
            val bx = x + random.nextInt(maxOf(1, width - w))
            val by = y + random.nextInt(maxOf(1, height - h))
            g.color = palette[random.nextInt(palette.size)]
            g.fillRect(bx, by, w, h)
            g.color = Color(25, 25, 25)
            g.drawRect(bx, by, w, h)
        }
    }

    private inline fun draw(
        img: BufferedImage,
        block: (Graphics2D) -> Unit,
    ) {
        val g = img.createGraphics()
        try {
            g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON)
            g.setRenderingHint(RenderingHints.KEY_TEXT_ANTIALIASING, RenderingHints.VALUE_TEXT_ANTIALIAS_ON)
            g.setRenderingHint(RenderingHints.KEY_RENDERING, RenderingHints.VALUE_RENDER_QUALITY)
            block(g)
        } finally {
            g.dispose()
        }
    }
}

/** Reads JPEG structure straight from the bytes, independent of the engine's own helpers. */
internal object JpegSof {
    fun samplingFactors(path: java.nio.file.Path): List<Pair<Int, Int>> {
        val bytes =
            java.nio.file.Files
                .readAllBytes(path)
        var i = 2
        while (i + 9 < bytes.size) {
            val marker = bytes[i + 1].toInt() and 0xFF
            val length = ((bytes[i + 2].toInt() and 0xFF) shl 8) or (bytes[i + 3].toInt() and 0xFF)
            if (marker in 0xC0..0xC2) {
                val count = bytes[i + 9].toInt() and 0xFF
                return (0 until count).map {
                    val packed = bytes[i + 10 + it * 3 + 1].toInt() and 0xFF
                    (packed shr 4) to (packed and 0x0F)
                }
            }
            i += 2 + length
        }
        error("no SOF marker in $path")
    }

    fun headerSize(path: java.nio.file.Path): IntArray {
        val reader =
            javax.imageio.ImageIO
                .getImageReadersByFormatName("jpeg")
                .next()
        try {
            javax.imageio.ImageIO.createImageInputStream(path.toFile()).use { input ->
                reader.setInput(input, true, true)
                return intArrayOf(reader.getWidth(0), reader.getHeight(0))
            }
        } finally {
            reader.dispose()
        }
    }
}
