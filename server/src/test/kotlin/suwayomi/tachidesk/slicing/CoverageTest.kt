package suwayomi.tachidesk.slicing

import org.junit.jupiter.api.Assertions.assertArrayEquals
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.awt.image.BufferedImage
import java.nio.file.Files
import java.nio.file.Path
import javax.imageio.ImageIO

class CoverageTest {
    private val config = SliceConfig()

    @TempDir
    lateinit var temp: Path

    private fun plan(img: BufferedImage): SlicePlan = SlicePlanner(config).plan(RowAnalyzer(config).analyze(ImageRowSource(img)))

    private fun assertExactCoverage(
        plan: SlicePlan,
        sourceHeight: Int,
    ) {
        assertEquals(0, plan.slices.first().sourceY)
        assertEquals(sourceHeight, plan.slices.last().sourceEnd)
        plan.slices.forEachIndexed { i, slice ->
            assertEquals(i, slice.index)
            assertTrue(slice.height > 0)
            if (i > 0) assertEquals(plan.slices[i - 1].sourceEnd, slice.sourceY)
        }
        assertEquals(sourceHeight, plan.slices.sumOf { it.height })
    }

    @Test
    fun planCoversEveryRowForEveryShape() {
        val cases =
            listOf(
                SyntheticPages.busyPage(4000),
                SyntheticPages.panelPage(8000, listOf(1200..1239, 2400..2439, 3600..3639)),
                SyntheticPages.textPage(3000, (80..2900 step 70).toList()).image,
                SyntheticPages.darkPanelPage(5000, listOf(1100..1149, 2300..2349, 3500..3549)),
            )
        cases.forEachIndexed { i, img ->
            val plan = plan(img)
            assertExactCoverage(plan, img.height)
            assertTrue(plan.sliceCount >= 1, "case $i produced no slices")
            if (plan.sliceCount > 1) {
                plan.cuts.forEach { cut ->
                    assertTrue(cut.y in 1 until img.height, "case $i cut at ${cut.y}")
                }
            }
        }
    }

    @Test
    fun slicesRebuildTheSourcePixelsExactly() {
        val img = SyntheticPages.panelPage(3000, listOf(900..939, 2000..2039))
        val plan = plan(img)
        val slicer = ImageSlicer()
        val crops = slicer.crop(img, plan)

        val width = img.width
        val source = IntArray(width * img.height)
        img.getRGB(0, 0, width, img.height, source, 0, width)

        assertEquals(plan.sliceCount, crops.size)
        crops.forEachIndexed { i, crop ->
            val slice = plan.slices[i]
            assertEquals(width, crop.width)
            assertEquals(slice.height, crop.height)
            val pixels = IntArray(width * crop.height)
            crop.getRGB(0, 0, width, crop.height, pixels, 0, width)
            assertArrayEquals(
                source.copyOfRange(slice.sourceY * width, slice.sourceEnd * width),
                pixels,
                "slice $i does not match source rows ${slice.sourceY}..${slice.sourceEnd}",
            )
        }
    }

    @Test
    fun jpegSlicesAreSequentialCoverThePageAndStay444() {
        val img = SyntheticPages.panelPage(4200, listOf(1000..1039, 2100..2139, 3200..3239))
        val plan = plan(img)
        val source = temp.resolve("page.jpg")
        ImageIO.write(img, "jpg", source.toFile())
        val outDir = temp.resolve("slices")

        val outputs = ImageSlicer(quality = 0.95f).write(source, plan, outDir)

        assertEquals(plan.sliceCount, outputs.size)
        assertEquals(plan.sourceHeight, outputs.sumOf { it.height })
        outputs.forEachIndexed { i, output ->
            assertEquals(i, output.index)
            assertEquals("%03d.jpg".format(i + 1), output.file.fileName.toString())
            assertTrue(output.bytes > 0, "slice $i is empty")
            val size = JpegSof.headerSize(output.file)
            assertEquals(img.width, size[0])
            assertEquals(output.height, size[1])
            val sampling = JpegSof.samplingFactors(output.file)
            assertEquals(3, sampling.size)
            assertTrue(sampling.all { it == (1 to 1) }, "slice $i is not 4:4:4: $sampling")
        }
        val files = Files.list(outDir).use { it.map { p -> p.fileName.toString() }.sorted().toList() }
        assertEquals(outputs.map { it.file.fileName.toString() }.sorted(), files)
    }

    @Test
    fun shortPageStaysOneImage() {
        val img = SyntheticPages.panelPage(1000, listOf(400..439))
        val plan = plan(img)

        assertEquals(1, plan.sliceCount, "a page under the minimum should not be cut")
        assertEquals(0, plan.cuts.size)
        assertEquals(1000, plan.slices.single().height)
    }

    @Test
    fun oneImageChapterIsProcessedNotSkipped() {
        val img = SyntheticPages.panelPage(5000, listOf(1650..1689, 3300..3339))
        val plan = plan(img)

        assertTrue(plan.sliceCount >= 2, "a single very long image must produce slices")
        assertExactCoverage(plan, 5000)
    }

    @Test
    fun plansWithGapsAreRejected() {
        val slices = listOf(Slice(0, 0, 100), Slice(1, 150, 50))
        val cuts = listOf(CutDecision(150, 0.5, CutKind.QUIET, 0.0))
        assertThrows(IllegalArgumentException::class.java) {
            SlicePlan(1240, 200, slices, cuts, 0.0)
        }
    }
}
