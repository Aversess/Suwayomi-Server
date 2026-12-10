package suwayomi.tachidesk.slicing

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.awt.image.BufferedImage
import java.nio.file.Files
import java.nio.file.Path
import javax.imageio.ImageIO

class TallImageTest {
    private val config = SliceConfig()
    private val pageWidth = SyntheticPages.WIDTH

    @TempDir
    lateinit var temp: Path

    private fun writeTallSource(
        path: Path,
        height: Int,
        gutters: List<IntRange>,
    ) {
        val img: BufferedImage = SyntheticPages.panelPage(height, gutters)
        ImageIO.write(img, "jpg", path.toFile())
    }

    @Test
    fun fortyThousandPixelPageIsSlicedFromTheFile() {
        val height = 40000
        val gutters = (1..33).map { i -> (i * 1200)..(i * 1200 + 39) }
        val source = temp.resolve("tall.jpg")
        writeTallSource(source, height, gutters)
        System.gc()

        val started = System.nanoTime()
        val rowSource = openRowSource(source, config.analysisColumnStride)
        try {
            val expectedWidth = (pageWidth + config.analysisColumnStride - 1) / config.analysisColumnStride
            assertEquals(expectedWidth, rowSource.width, "analysis should decode a horizontally subsampled raster")
            assertEquals(height, rowSource.height)

            val strip = RowAnalyzer(config).analyze(rowSource)
            val plan = SlicePlanner(config).plan(strip, outputWidth = pageWidth)
            val analysedMs = (System.nanoTime() - started) / 1_000_000

            assertEquals(height, plan.slices.sumOf { it.height })
            assertTrue(plan.sliceCount >= 15, "40000px with 1200px gutters produced ${plan.sliceCount} slices")
            plan.cuts.forEach { cut ->
                assertTrue(gutters.any { cut.y in it }, "cut at ${cut.y} is outside every gutter")
            }
            plan.slices.forEach { slice ->
                assertTrue(slice.height in 1..height, "slice ${slice.index} height ${slice.height}")
            }

            val outDir = temp.resolve("slices")
            val outputs = ImageSlicer(0.95f).write(source, plan, outDir)
            assertEquals(plan.sliceCount, outputs.size)
            assertEquals(height, outputs.sumOf { it.height })
            outputs.forEach { output ->
                val size = JpegSof.headerSize(output.file)
                assertEquals(pageWidth, size[0])
                assertEquals(output.height, size[1])
                assertTrue(JpegSof.samplingFactors(output.file).all { it == (1 to 1) })
            }
            val files = Files.list(outDir).use { it.count() }
            assertEquals(plan.sliceCount.toLong(), files)
            val totalBytes = outputs.sumOf { it.bytes }
            val elapsedMs = (System.nanoTime() - started) / 1_000_000
            println(
                "tall page: ${plan.sliceCount} slices, analyse+plan ${analysedMs}ms, " +
                    "analyse+plan+write ${elapsedMs}ms, ${totalBytes / 1024} KiB, heap max ${Runtime.getRuntime().maxMemory() / (1024 * 1024)} MiB",
            )
        } finally {
            rowSource.close()
        }
    }

    @Test
    fun sliceCountScalesWithPageHeightInsteadOfBeingCapped() {
        val gutters: (Int) -> List<IntRange> = { height -> (1..(height / 900)).map { i -> (i * 900)..(i * 900 + 19) } }
        val tall = SlicePlanner(config).plan(RowAnalyzer(config).analyze(ImageRowSource(SyntheticPages.panelPage(36400, gutters(36400)))))
        val half = SlicePlanner(config).plan(RowAnalyzer(config).analyze(ImageRowSource(SyntheticPages.panelPage(18200, gutters(18200)))))

        assertEquals(36400, tall.slices.sumOf { it.height })
        assertEquals(18200, half.slices.sumOf { it.height })
        assertTrue(tall.sliceCount >= 15, "36400px produced only ${tall.sliceCount} slices")
        assertTrue(
            tall.slices.all { it.height <= config.maxSliceHeight },
            "slices above max height were left whole: ${tall.slices.map { it.height }}",
        )
        assertTrue(
            tall.sliceCount >= 2 * half.sliceCount - 2,
            "slice count must scale with height: ${half.sliceCount} at 18200px, ${tall.sliceCount} at 36400px",
        )
    }
}
