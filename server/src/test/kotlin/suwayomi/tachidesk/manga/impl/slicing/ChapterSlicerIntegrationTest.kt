package suwayomi.tachidesk.manga.impl.slicing

/*
 * Copyright (C) Contributors to the Suwayomi project
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonObject
import org.jetbrains.exposed.v1.jdbc.insertAndGetId
import org.jetbrains.exposed.v1.jdbc.transactions.transaction
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNotNull
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import suwayomi.tachidesk.manga.impl.util.getChapterCbzPath
import suwayomi.tachidesk.manga.impl.util.getChapterDownloadPath
import suwayomi.tachidesk.manga.impl.util.getMangaDownloadDir
import suwayomi.tachidesk.manga.model.table.ChapterTable
import suwayomi.tachidesk.server.ApplicationDirs
import suwayomi.tachidesk.server.serverConfig
import suwayomi.tachidesk.slicing.SyntheticPages
import suwayomi.tachidesk.test.ApplicationTest
import suwayomi.tachidesk.test.createLibraryManga
import uy.kohesive.injekt.injectLazy
import java.nio.file.Files
import java.nio.file.Path
import java.time.Instant
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream
import javax.imageio.ImageIO
import kotlin.io.path.name

/**
 * Drives [ChapterSlicer] against the real download layout: manga and chapter rows in the Exposed
 * database, chapter folders produced by `getChapterDownloadPath` / `getChapterCbzPath`, and the
 * pipeline rooted at the same downloads directory the server uses.
 */
class ChapterSlicerIntegrationTest : ApplicationTest() {
    private val applicationDirs: ApplicationDirs by injectLazy()

    private val stateStore = SliceStateStore()

    @Test
    fun `slicing is skipped while the download setting is off`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Disabled", "Chapter 1")
            writePages(chapterFolder(mangaId, chapterId), listOf(2600))

            val config = serverConfig.sliceImages
            val previous = config.value
            try {
                config.value = false
                assertNull(ChapterSlicer.sliceIfEnabled(mangaId, chapterId))
                assertFalse(Files.exists(targetDir(mangaId, chapterId)))

                config.value = true
                val report = ChapterSlicer.sliceIfEnabled(mangaId, chapterId)
                assertEquals(SliceStatus.DONE, report?.status, report?.error)
            } finally {
                config.value = previous
            }
        }

    @Test
    fun `folder download is sliced through the downloader paths`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Folder", "Chapter 1")
            val source = chapterFolder(mangaId, chapterId)
            writePages(source, listOf(2600, 1900))

            val report = ChapterSlicer.slice(mangaId, chapterId)

            assertEquals(SliceStatus.DONE, report.status, report.error)
            assertEquals(2, report.pages)
            assertTrue(report.slices > 0)
            assertNotNull(report.lastSuccess)
            val output = Path.of(report.output!!).toAbsolutePath().normalize()
            assertEquals(targetDir(mangaId, chapterId), output)
            assertCoverage(targetDir(mangaId, chapterId), listOf(2600, 1900))
        }

    @Test
    fun `unchanged chapter is skipped on the second run`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Skip", "Chapter 1")
            writePages(chapterFolder(mangaId, chapterId), listOf(2400))

            val first = ChapterSlicer.slice(mangaId, chapterId)
            val second = ChapterSlicer.slice(mangaId, chapterId)

            assertEquals(SliceStatus.DONE, first.status, first.error)
            assertEquals(SliceStatus.SKIPPED_UNCHANGED, second.status)
            assertEquals(first.attemptId, second.attemptId)
            assertCoverage(targetDir(mangaId, chapterId), listOf(2400))
        }

    @Test
    fun `cbz download is sliced`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Cbz", "Chapter 1")
            val cbz = Path.of(getChapterCbzPath(mangaId, chapterId))
            Files.createDirectories(cbz.parent)
            writeCbz(cbz, listOf(2100, 1700))
            assertFalse(Files.exists(chapterFolder(mangaId, chapterId)))

            val report = ChapterSlicer.slice(mangaId, chapterId)

            assertEquals(SliceStatus.DONE, report.status, report.error)
            assertEquals(2, report.pages)
            assertCoverage(targetDir(mangaId, chapterId), listOf(2100, 1700))
        }

    @Test
    fun `failed reprocessing keeps the previous success`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Failure", "Chapter 1")
            val source = chapterFolder(mangaId, chapterId)
            writePages(source, listOf(2300, 1800))
            val success = ChapterSlicer.slice(mangaId, chapterId)
            assertEquals(SliceStatus.DONE, success.status, success.error)
            val target = targetDir(mangaId, chapterId)
            val manifestBefore = readManifest(target)

            // Bytes without a JPEG header fail the attempt before anything is written.
            Files.writeString(source.resolve("page-01.jpg"), "not a jpeg")
            val failed = ChapterSlicer.slice(mangaId, chapterId)

            assertEquals(SliceStatus.FAILED, failed.status)
            assertNotNull(failed.error)
            assertEquals(success.attemptId, failed.lastSuccess?.attemptId)
            assertEquals(manifestBefore.attemptId, readManifest(target).attemptId)
            assertCoverage(target, listOf(2300, 1800), decoded = false)

            val state = stateStore.read(stateFile(mangaId, chapterId))
            assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)
            assertEquals(success.attemptId, state.lastSuccess?.attemptId)
        }

    @Test
    fun `startup recovery restores output interrupted mid commit`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Recover Rename", "Chapter 1")
            writePages(chapterFolder(mangaId, chapterId), listOf(2200, 1600))
            val success = ChapterSlicer.slice(mangaId, chapterId)
            assertEquals(SliceStatus.DONE, success.status, success.error)
            val target = targetDir(mangaId, chapterId)
            val stateDir = stateDir(mangaId, chapterId)
            val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
            val committed = stateStore.read(stateFile)

            // Crash between the two renames: the previous output sits in previous-<id>, staging never landed.
            FsOps.move(target, stateDir.resolve(SlicePipeline.PREVIOUS_PREFIX + success.attemptId))
            assertFalse(Files.exists(target))
            stateStore.write(
                stateFile,
                committed.withAttempt(committed.lastAttempt!!.copy(state = SliceAttemptState.COMMITTING)),
            )

            ChapterSlicer.recover()

            assertTrue(Files.exists(target.resolve(SlicePipeline.MANIFEST)))
            assertEquals(success.attemptId, readManifest(target).attemptId)
            val recovered = stateStore.read(stateFile)
            assertEquals(SliceAttemptState.DONE, recovered.lastAttempt?.state)
            assertEquals(success.attemptId, recovered.lastSuccess?.attemptId)
        }

    @Test
    fun `startup recovery discards staging and fails the interrupted attempt`() =
        runBlocking {
            val (mangaId, chapterId) = newChapter("Slicer IT Recover Staging", "Chapter 1")
            writePages(chapterFolder(mangaId, chapterId), listOf(2000))
            val success = ChapterSlicer.slice(mangaId, chapterId)
            assertEquals(SliceStatus.DONE, success.status, success.error)
            val target = targetDir(mangaId, chapterId)
            val stateDir = stateDir(mangaId, chapterId)
            val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
            val committed = stateStore.read(stateFile)

            // Crash after staging was written but before the commit renamed anything.
            val interruptedId = "interrupted-attempt"
            val staging = stateDir.resolve(SlicePipeline.STAGING_PREFIX + interruptedId)
            Files.createDirectories(staging.resolve(SlicePipeline.WORK_PARTS))
            Files.writeString(staging.resolve("partial.jpg"), "partial")
            stateStore.write(
                stateFile,
                committed.withAttempt(
                    AttemptRecord(
                        attemptId = interruptedId,
                        startedAt = Instant.EPOCH.toString(),
                        state = SliceAttemptState.RUNNING,
                    ),
                ),
            )

            ChapterSlicer.recover()

            assertFalse(Files.exists(staging), "an unfinished staging directory must be discarded")
            assertEquals(success.attemptId, readManifest(target).attemptId)
            val recovered = stateStore.read(stateFile)
            assertEquals(SliceAttemptState.FAILED, recovered.lastAttempt?.state)
            assertTrue(recovered.lastAttempt?.error?.contains("interrupted") == true)
            assertEquals(success.attemptId, recovered.lastSuccess?.attemptId)
        }

    private fun newChapter(
        mangaTitle: String,
        chapterName: String,
    ): Pair<Int, Int> {
        val mangaId = createLibraryManga(mangaTitle)
        val chapterId =
            transaction {
                ChapterTable
                    .insertAndGetId {
                        it[url] = chapterName
                        it[name] = chapterName
                        it[sourceOrder] = 1
                        it[isRead] = false
                        it[manga] = mangaId
                        it[memo] = JsonObject(emptyMap())
                    }.value
            }
        // A previous run of this class leaves the same folder names behind; start from clean paths.
        FsOps.deleteRecursively(chapterFolder(mangaId, chapterId))
        FsOps.deleteRecursively(Path.of(runBlocking { getChapterCbzPath(mangaId, chapterId) }))
        FsOps.deleteRecursively(targetDir(mangaId, chapterId))
        return mangaId to chapterId
    }

    private fun chapterFolder(
        mangaId: Int,
        chapterId: Int,
    ): Path = runBlocking { Path.of(getChapterDownloadPath(mangaId, chapterId)) }.toAbsolutePath().normalize()

    private fun targetDir(
        mangaId: Int,
        chapterId: Int,
    ): Path = outputRoot().resolve(mangaFolder(mangaId)).resolve(chapterFolder(mangaId, chapterId).name)

    private fun outputRoot(): Path =
        Path
            .of(applicationDirs.downloadsRoot)
            .toAbsolutePath()
            .normalize()
            .resolve(SlicePipeline.OUTPUT_DIR_NAME)

    private fun mangaFolder(mangaId: Int): String {
        val downloads = Path.of(applicationDirs.downloadsRoot).toAbsolutePath().normalize()
        val mangaDir = Path.of(runBlocking { getMangaDownloadDir(mangaId) }).toAbsolutePath().normalize()
        return downloads.relativize(mangaDir).joinToString("/") { it.toString() }
    }

    private fun stateDir(
        mangaId: Int,
        chapterId: Int,
    ): Path = outputRoot().resolve(mangaFolder(mangaId)).resolve(SlicePipeline.WORK_DIR).resolve(chapterId.toString())

    private fun stateFile(
        mangaId: Int,
        chapterId: Int,
    ): Path = stateDir(mangaId, chapterId).resolve(SlicePipeline.STATE_FILE)

    private fun writePages(
        folder: Path,
        heights: List<Int>,
    ) {
        Files.createDirectories(folder)
        heights.forEachIndexed { index, height ->
            val file = folder.resolve("page-%02d.jpg".format(index + 1))
            ImageIO.write(page(height, index), "jpg", file.toFile())
        }
    }

    private fun writeCbz(
        cbz: Path,
        heights: List<Int>,
    ) {
        ZipOutputStream(Files.newOutputStream(cbz)).use { zip ->
            heights.forEachIndexed { index, height ->
                zip.putNextEntry(ZipEntry("page-%02d.jpg".format(index + 1)))
                ImageIO.write(page(height, index), "jpg", zip)
                zip.closeEntry()
            }
        }
    }

    private fun page(
        height: Int,
        index: Int,
    ) = SyntheticPages.panelPage(
        height,
        gutters = listOf(1, 2, 3).map { quarter -> (height * quarter / 4) until (height * quarter / 4 + 12) },
        seed = 700 + index,
    )

    private fun readManifest(target: Path): SliceManifest =
        SliceStateStore.DEFAULT_JSON.decodeFromString(
            SliceManifest.serializer(),
            Files.readString(target.resolve(SlicePipeline.MANIFEST)),
        )

    /**
     * Asserts exact pixel coverage in reading order: the slices of a page stack back to the source
     * height, and every committed file decodes to the size the manifest claims.
     */
    private fun assertCoverage(
        target: Path,
        sourceHeights: List<Int>,
        decoded: Boolean = true,
    ) {
        val manifest = readManifest(target)
        assertEquals(sourceHeights.size, manifest.pages)
        assertEquals(manifest.images.size, manifest.sliceCount)

        val byPage = manifest.images.groupBy { it.page }
        sourceHeights.indices.forEach { page ->
            val slices = byPage[page] ?: error("page $page has no slices")
            assertEquals(
                sourceHeights[page],
                slices.sumOf { it.height },
                "page $page coverage differs from the source height",
            )
            if (decoded) {
                slices.forEach { slice ->
                    val raster = ImageIO.read(target.resolve(slice.name).toFile())
                    assertNotNull(raster, "slice ${slice.name} is not a readable JPEG")
                    assertEquals(slice.width, raster.width, "width of ${slice.name}")
                    assertEquals(slice.height, raster.height, "height of ${slice.name}")
                }
            }
        }

        val pages = manifest.images.map { it.page }
        assertEquals(pages.sorted(), pages, "slices must be listed in reading order")
    }
}
