package suwayomi.tachidesk.slicing

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class CutPlacementTest {
    private val config = SliceConfig()

    private fun strip(img: java.awt.image.BufferedImage): RowStrip = RowAnalyzer(config).analyze(ImageRowSource(img))

    private fun plan(img: java.awt.image.BufferedImage): SlicePlan = SlicePlanner(config).plan(strip(img))

    @Test
    fun cutsLandInsideKnownGutters() {
        val gutters = listOf(1000..1039, 2200..2239, 3400..3439, 4600..4639, 5800..5839, 7000..7039)
        val plan = plan(SyntheticPages.panelPage(8000, gutters))

        assertTrue(plan.sliceCount >= 4, "expected at least 4 slices, got ${plan.sliceCount}")
        plan.cuts.forEach { cut ->
            assertTrue(gutters.any { cut.y in it }, "cut at ${cut.y} is outside every gutter")
            assertEquals(CutKind.GUTTER, cut.kind, "cut at ${cut.y} should be a gutter seam")
        }
    }

    @Test
    fun gutterCentresOutscoreArtRows() {
        val gutters = listOf(1000..1059)
        val strip = strip(SyntheticPages.panelPage(3000, gutters))
        val quality = CutScorer(config).qualities(strip)

        val centre = quality[1030]
        val art = quality[1500]
        assertTrue(centre >= 0.95, "gutter centre scored $centre")
        assertTrue(art < 0.60, "art row scored $art and would compete with a gutter")
        assertTrue(centre > art)
    }

    @Test
    fun textLinesAreNeverCut() {
        val page = SyntheticPages.textPage(6000, (100..5900 step 70).toList())
        val plan = plan(page.image)

        assertTrue(plan.sliceCount >= 2, "expected the text page to be split, got ${plan.sliceCount}")
        plan.cuts.forEach { cut ->
            page.lines.forEach { line ->
                assertFalse(cut.y in line, "cut at ${cut.y} crosses text line $line")
                assertFalse(cut.y - 1 in line, "cut at ${cut.y} starts inside text line $line")
            }
        }
    }

    @Test
    fun speechBubblesAreNotCut() {
        val bubbles =
            listOf(
                SyntheticPages.Bubble(170, 300, 900, 420),
                SyntheticPages.Bubble(170, 1800, 900, 420),
                SyntheticPages.Bubble(170, 3300, 900, 420),
            )
        val art = listOf(0..250, 800..1720, 2300..3220, 3800..5200)
        val plan = plan(SyntheticPages.bubblePage(5200, bubbles, art))

        assertTrue(plan.sliceCount >= 2, "expected the bubble page to be split, got ${plan.sliceCount}")
        plan.cuts.forEach { cut ->
            bubbles.forEach { bubble ->
                assertFalse(cut.y in bubble.rows, "cut at ${cut.y} runs through bubble ${bubble.rows}")
                assertFalse(cut.y - 1 in bubble.rows, "cut at ${cut.y} clips bubble ${bubble.rows}")
            }
        }
    }

    @Test
    fun darkPageGuttersAreRecognised() {
        val gutters = listOf(900..949, 1900..1949, 2900..2949, 3900..3949)
        val strip = strip(SyntheticPages.darkPanelPage(5000, gutters))
        val plan = SlicePlanner(config).plan(strip)

        assertTrue(plan.sliceCount >= 2, "expected the dark page to be split, got ${plan.sliceCount}")
        plan.cuts.forEach { cut ->
            assertTrue(gutters.any { cut.y in it }, "cut at ${cut.y} left the dark gutters")
            assertTrue(strip.features[cut.y - 1].gutter && strip.features[cut.y].gutter, "cut at ${cut.y} is not on paper")
        }
    }

    @Test
    fun saturatedColourBandsAreNotCut() {
        val band = 2000..2600
        val gutters = listOf(1200..1239, 2800..2839, 4000..4039, 5200..5239)
        val plan = plan(SyntheticPages.coloredBandPage(6400, gutters, band))

        assertTrue(plan.sliceCount >= 2)
        plan.cuts.forEach { cut ->
            assertFalse(cut.y in band, "cut at ${cut.y} runs through the colour band $band")
        }
    }

    @Test
    fun shortTailIsRebalancedInsteadOfLeftHanging() {
        val gutters = listOf(1150..1189, 2350..2389, 3550..3589, 4700..4739)
        val plan = plan(SyntheticPages.panelPage(4800, gutters))

        plan.slices.forEach { slice ->
            assertTrue(
                slice.height >= config.minSliceHeight,
                "slice ${slice.index} is ${slice.height}px, below ${config.minSliceHeight}; heights=${plan.slices.map { it.height }}",
            )
        }
    }

    @Test
    fun busyImageWithoutGuttersSplitsOnlyUnderHeightPressure() {
        val strip = strip(SyntheticPages.busyPage(20000))
        val plan = SlicePlanner(config).plan(strip)

        assertTrue(plan.sliceCount >= 2, "a 20000px image with no gutter must still be split")
        assertTrue(plan.cuts.all { it.kind != CutKind.GUTTER }, "a gutter was reported where none exists")
        val edges = strip.features.map { it.edge }.sorted()
        val p90 = edges[(edges.size * 9) / 10]
        plan.cuts.forEach { cut ->
            assertTrue(
                strip.features[cut.y].edge <= p90,
                "cut at ${cut.y} is in the busiest decile (${strip.features[cut.y].edge} > $p90)",
            )
        }
    }

    @Test
    fun panelBorderLinesActAsCutBoundaries() {
        val borders = listOf(2000, 4000)
        val plan = plan(SyntheticPages.borderedPanelPage(6000, borders))

        assertTrue(plan.sliceCount >= 2, "expected the bordered page to be split, got ${plan.sliceCount}")
        plan.cuts.forEach { cut ->
            assertTrue(
                borders.any { kotlin.math.abs(cut.y - it) <= 60 },
                "cut at ${cut.y} is far from every panel border $borders",
            )
        }
    }

    @Test
    fun oneVeryLongPanelIsSplitWithoutGutters() {
        val plan = plan(SyntheticPages.busyPage(12000, seed = 71))

        assertTrue(plan.sliceCount >= 2)
        assertEquals(12000, plan.slices.sumOf { it.height })
    }
}
