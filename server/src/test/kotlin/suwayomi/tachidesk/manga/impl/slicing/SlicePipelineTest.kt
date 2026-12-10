package suwayomi.tachidesk.manga.impl.slicing

import org.apache.commons.compress.archivers.zip.ZipArchiveEntry
import org.apache.commons.compress.archivers.zip.ZipArchiveOutputStream
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertNotNull
import org.junit.jupiter.api.Assertions.assertNull
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import suwayomi.tachidesk.slicing.JpegSof
import suwayomi.tachidesk.slicing.SliceConfig
import suwayomi.tachidesk.slicing.SyntheticPages
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.attribute.FileTime
import java.security.MessageDigest
import javax.imageio.ImageIO

/**
 * Exercises the pipeline against real folders and archives on disk: the same code paths the downloader
 * feeds, without a database or a running server.
 */
class SlicePipelineTest {
    private val config = SliceConfig()

    private fun pipeline(root: Path): SlicePipeline = SlicePipeline(root, config)

    /** 40 px paper gutters every 1000 rows: wide enough to survive the q75 4:2:0 JPEG round trip. */
    private fun gutters(height: Int): List<IntRange> = (1 until height / 1000).map { it * 1000..it * 1000 + 39 }

    private fun writePages(
        folder: Path,
        heights: List<Int>,
        prefix: String = "001",
    ): List<Path> {
        Files.createDirectories(folder)
        return heights.mapIndexed { index, height ->
            val file = folder.resolve("$prefix-${(index + 1).toString().padStart(3, '0')}.jpg")
            ImageIO.write(SyntheticPages.panelPage(height = height, gutters = gutters(height)), "jpg", file.toFile())
            file
        }
    }

    private fun writeCbz(
        file: Path,
        heights: List<Int>,
    ) {
        Files.createDirectories(file.parent)
        ZipArchiveOutputStream(file.toFile()).use { zip ->
            heights.forEachIndexed { index, height ->
                val tmp = Files.createTempFile("page", ".jpg")
                ImageIO.write(SyntheticPages.panelPage(height = height, gutters = gutters(height)), "jpg", tmp.toFile())
                zip.putArchiveEntry(ZipArchiveEntry("page-${(index + 1).toString().padStart(3, '0')}.jpg"))
                Files.newInputStream(tmp).use { it.copyTo(zip) }
                zip.closeArchiveEntry()
                Files.deleteIfExists(tmp)
            }
        }
    }

    private fun stateOf(
        root: Path,
        mangaFolder: String,
        chapterId: Int,
    ): SliceChapterState =
        SliceStateStore().read(
            root
                .resolve(mangaFolder)
                .resolve(SlicePipeline.WORK_DIR)
                .resolve(chapterId.toString())
                .resolve(SlicePipeline.STATE_FILE),
        )

    private fun sha256(path: Path): String {
        val digest = MessageDigest.getInstance("SHA-256")
        Files.newInputStream(path).use { input ->
            val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                digest.update(buffer, 0, read)
            }
        }
        return digest.digest().toHex()
    }

    @Test
    fun `folder chapter is sliced into ordered jpegs that cover every row`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-a/chapter-1")
        val originals = writePages(downloads, listOf(2400, 1200, 3200))
        val before = originals.associateWith { sha256(it) }
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)

        val report =
            ChapterSource.open(downloads, null)!!.use { source ->
                ChapterSlicerCall(pipeline).slice(source = source, mangaFolder = "source/manga-a", chapterFolder = "chapter-1")
            }

        assertEquals(SliceStatus.DONE, report.status, report.error)
        assertEquals(3, report.pages)
        val target = root.resolve("source/manga-a/chapter-1")
        val manifest =
            SliceStateStore.DEFAULT_JSON.decodeFromString(
                SliceManifest.serializer(),
                Files.readString(target.resolve(SlicePipeline.MANIFEST)),
            )
        assertEquals(manifest.sliceCount, report.slices)
        assertTrue(manifest.sliceCount >= 3, "expected at least one slice per page")
        assertEquals((1..manifest.sliceCount).map { it.toString().padStart(4, '0') + ".jpg" }, manifest.images.map { it.name })
        assertEquals(manifest.images.map { it.page }.sorted(), manifest.images.map { it.page })

        manifest.images.forEach { image ->
            assertTrue(image.bytes > 0)
            assertEquals(image.bytes, Files.size(target.resolve(image.name)))
            val size = JpegSof.headerSize(target.resolve(image.name))
            assertEquals(image.width, size[0])
            assertEquals(image.height, size[1])
            assertTrue(JpegSof.samplingFactors(target.resolve(image.name)).all { it == 1 to 1 }, "${image.name} is not 4:4:4")
        }
        listOf(2400, 1200, 3200).forEachIndexed { page, height ->
            assertEquals(height, manifest.images.filter { it.page == page }.sumOf { it.height })
        }
        assertEquals(before, originals.associateWith { sha256(it) }, "originals must stay untouched")
        assertTrue(Files.list(target).use { it.toList() }.none { it.fileName.toString() == SlicePipeline.WORK_DIR })
    }

    @Test
    fun `cbz chapter produces the same ordered slices and leaves the archive untouched`(
        @TempDir tmp: Path,
    ) {
        val cbz = tmp.resolve("downloads/manga-b/chapter-2.cbz")
        writeCbz(cbz, listOf(2000, 2600))
        val before = sha256(cbz)
        val root = tmp.resolve("slices")

        val report =
            ChapterSource.open(tmp.resolve("downloads/manga-b/chapter-2"), cbz)!!.use { source ->
                ChapterSlicerCall(pipeline(root)).slice(source, "source/manga-b", "chapter-2")
            }

        assertEquals(SliceStatus.DONE, report.status, report.error)
        assertEquals(2, report.pages)
        assertTrue(report.slices >= 2)
        assertEquals(before, sha256(cbz))
        val target = root.resolve("source/manga-b/chapter-2")
        assertTrue(Files.isRegularFile(target.resolve("0001.jpg")))
        assertEquals(before, sha256(cbz))
    }

    @Test
    fun `a single image chapter is sliced normally`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-c/one-page")
        writePages(downloads, listOf(6000))
        val root = tmp.resolve("slices")

        val report =
            ChapterSource.open(downloads, null)!!.use { source ->
                ChapterSlicerCall(pipeline(root)).slice(source, "source/manga-c", "one-page")
            }

        assertEquals(SliceStatus.DONE, report.status, report.error)
        assertEquals(1, report.pages)
        assertTrue(report.slices >= 3, "a 6000 px page must be split, not dropped")
    }

    @Test
    fun `unchanged input is skipped and changed input is reprocessed`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-d/chapter")
        writePages(downloads, listOf(1600))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)

        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-d", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)
        val second = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-d", "chapter") }
        assertEquals(SliceStatus.SKIPPED_UNCHANGED, second.status)
        assertEquals(first.attemptId, second.attemptId)

        writePages(downloads.resolveSibling("chapter"), listOf(1600, 1600))
        val third = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-d", "chapter") }
        assertEquals(SliceStatus.DONE, third.status)
        assertEquals(2, third.pages)
    }

    @Test
    fun `a chapter without images is skipped without touching state`(
        @TempDir tmp: Path,
    ) {
        val empty = tmp.resolve("downloads/manga-e/empty")
        Files.createDirectories(empty)
        val existing = tmp.resolve("downloads/manga-e/chapter")
        writePages(existing, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)

        assertNull(ChapterSource.open(empty, null))
        val good = ChapterSource.open(existing, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-e", "chapter") }
        assertEquals(SliceStatus.DONE, good.status)
    }

    @Test
    fun `a failing attempt keeps the previous output and is reported separately`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-f/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)

        val good = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-f", "chapter") }
        assertEquals(SliceStatus.DONE, good.status)
        val target = root.resolve("s/manga-f/chapter")
        val slicesBefore = Files.list(target).use { it.toList() }.associate { it.fileName.toString() to sha256(it) }

        Files.writeString(downloads.resolve("002-001.jpg"), "not an image")
        val bad = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-f", "chapter") }

        assertEquals(SliceStatus.FAILED, bad.status)
        assertNotNull(bad.error)

        val state = stateOf(root, "s/manga-f", 7)
        assertEquals(good.attemptId, state.lastSuccess?.attemptId)
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)

        assertEquals(slicesBefore, Files.list(target).use { it.toList() }.associate { it.fileName.toString() to sha256(it) })
        assertTrue(
            Files
                .list(root.resolve("s/manga-f").resolve(SlicePipeline.WORK_DIR).resolve("7"))
                .use { it.toList() }
                .none { it.fileName.toString().startsWith(SlicePipeline.STAGING_PREFIX) },
            "a failed attempt must not leave a staging directory behind",
        )
    }

    @Test
    fun `an interrupted commit is rolled back to the previous successful output`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-g/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-g", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-g/chapter")
        val stateDir = root.resolve("s/manga-g").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
        val store = SliceStateStore()

        // Crash window: the committed directory was renamed aside and the process died before the staging rename.
        val previous = stateDir.resolve("${SlicePipeline.PREVIOUS_PREFIX}deadbeef")
        Files.move(target, previous)
        Files.createDirectories(stateDir.resolve("${SlicePipeline.STAGING_PREFIX}deadbeef"))
        store.write(
            stateFile,
            store.read(stateFile).withAttempt(
                AttemptRecord("deadbeef", "2026-01-01T00:00:00Z", state = SliceAttemptState.COMMITTING, pages = 1),
            ),
        )

        pipeline.recoverStateDirectory(stateDir)

        assertTrue(Files.isRegularFile(target.resolve(SlicePipeline.MANIFEST)), "previous output must be restored")
        assertFalse(Files.exists(previous))
        assertFalse(Files.exists(stateDir.resolve("${SlicePipeline.STAGING_PREFIX}deadbeef")))
        val state = store.read(stateFile)
        assertEquals(first.attemptId, state.lastSuccess?.attemptId)
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)

        val second = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-g", "chapter") }
        assertEquals(SliceStatus.SKIPPED_UNCHANGED, second.status)
    }

    @Test
    fun `a commit that completed before the crash is finalized on recovery`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-h/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-h", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val stateDir = root.resolve("s/manga-h").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
        val store = SliceStateStore()
        val committed = store.read(stateFile)
        // The rename landed, but the state write did not: the record still says COMMITTING, no success yet.
        store.write(
            stateFile,
            committed.copy(
                lastSuccess = null,
                lastAttempt = committed.lastAttempt!!.copy(state = SliceAttemptState.COMMITTING, slices = null),
            ),
        )

        pipeline.recoverStateDirectory(stateDir)

        val recovered = store.read(stateFile)
        assertEquals(SliceAttemptState.DONE, recovered.lastAttempt?.state)
        assertEquals(first.attemptId, recovered.lastSuccess?.attemptId)
        assertEquals(first.slices, recovered.lastSuccess?.slices)
    }

    /** Copies a slice directory so a test can stand in a verified backup. */
    private fun copyTree(
        source: Path,
        destination: Path,
    ) {
        Files.walk(source).use { stream ->
            stream.forEach { entry ->
                val target = destination.resolve(source.relativize(entry).toString())
                if (Files.isDirectory(entry)) Files.createDirectories(target) else Files.copy(entry, target)
            }
        }
    }

    @Test
    fun `stale backups and trash are removed once the committed output verifies`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-i/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-i", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-i/chapter")
        val stateDir = root.resolve("s/manga-i").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stale =
            listOf(
                "${SlicePipeline.PREVIOUS_PREFIX}1-old",
                "${SlicePipeline.ABORTED_PREFIX}x",
                "${SlicePipeline.TRASH_PREFIX}y",
            ).map { stateDir.resolve(it) }
        stale.forEach { Files.createDirectories(it) }

        pipeline.recoverStateDirectory(stateDir)

        stale.forEach { assertFalse(Files.exists(it), "stale ${it.fileName} must be removed once the output verifies") }
        assertTrue(Files.isRegularFile(target.resolve(SlicePipeline.MANIFEST)))
        assertEquals(first.attemptId, stateOf(root, "s/manga-i", 7).lastSuccess?.attemptId)
    }

    @Test
    fun `an unusable backup never replaces the committed output and the problem is recorded`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-j/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-j", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-j/chapter")
        val stateDir = root.resolve("s/manga-j").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
        val store = SliceStateStore()

        // The committed output loses a slice, and the only backup is an empty directory.
        Files.deleteIfExists(target.resolve("0001.jpg"))
        val broken = stateDir.resolve("${SlicePipeline.PREVIOUS_PREFIX}2-broken")
        Files.createDirectories(broken)
        store.write(
            stateFile,
            store.read(stateFile).withAttempt(
                AttemptRecord("crashed", "2026-01-01T00:00:00Z", state = SliceAttemptState.COMMITTING, seq = 2),
            ),
        )

        pipeline.recoverStateDirectory(stateDir)

        val state = store.read(stateFile)
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)
        val error = state.lastAttempt?.error ?: ""
        assertTrue(error.startsWith(SlicePipeline.RECOVERY_PROBLEM), "the failure must name the recovery problem: $error")
        assertTrue(error.contains("incomplete"), error)
        assertTrue(Files.exists(broken), "an unusable backup must not be deleted")
        assertFalse(Files.exists(target.resolve("0001.jpg")), "the unverified backup must not be moved over the output")
        assertTrue(
            Files.list(stateDir).use { it.toList() }.none { it.fileName.toString().startsWith(SlicePipeline.ABORTED_PREFIX) },
            "nothing may be moved aside when the backup itself is unusable",
        )
    }

    @Test
    fun `recovery does not finalize an attempt whose manifest names a missing slice`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-k/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-k", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-k/chapter")
        val stateDir = root.resolve("s/manga-k").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
        val store = SliceStateStore()
        val committed = store.read(stateFile)

        // The manifest still names the attempt and validates; only the directory itself is short a file.
        Files.deleteIfExists(target.resolve("0001.jpg"))
        store.write(
            stateFile,
            committed.copy(
                lastSuccess = null,
                lastAttempt = committed.lastAttempt!!.copy(state = SliceAttemptState.COMMITTING),
            ),
        )

        pipeline.recoverStateDirectory(stateDir)

        val state = store.read(stateFile)
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state, "a manifest alone must not establish a complete commit")
        assertTrue(state.lastAttempt?.error?.startsWith(SlicePipeline.RECOVERY_PROBLEM) == true, state.lastAttempt?.error)
        assertNull(state.lastSuccess)
        assertTrue(Files.isRegularFile(target.resolve(SlicePipeline.MANIFEST)), "the inconsistent output is kept for inspection")
    }

    @Test
    fun `the newest backup is chosen by recorded sequence, not by modification time`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-l/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-l", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-l/chapter")
        val stateDir = root.resolve("s/manga-l").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val junkOne = stateDir.resolve("${SlicePipeline.PREVIOUS_PREFIX}1-old")
        val junkTwo = stateDir.resolve("${SlicePipeline.PREVIOUS_PREFIX}2-old")
        val good = stateDir.resolve("${SlicePipeline.PREVIOUS_PREFIX}3-good")
        Files.createDirectories(junkOne)
        Files.createDirectories(junkTwo)
        copyTree(target, good)
        Files.move(target, tmp.resolve("moved-away"))

        // Modification times contradict the recorded sequence: the junk is newer than the real backup.
        val newest = FileTime.fromMillis(1_700_000_000_000)
        Files.setLastModifiedTime(junkOne, newest)
        Files.setLastModifiedTime(junkTwo, FileTime.fromMillis(newest.toMillis() + 1_000))
        Files.setLastModifiedTime(good, FileTime.fromMillis(newest.toMillis() - 10_000))

        pipeline.recoverStateDirectory(stateDir)

        assertTrue(Files.isRegularFile(target.resolve(SlicePipeline.MANIFEST)), "the sequence-3 backup must be restored")
        assertEquals(first.attemptId, readManifestOf(target).attemptId)
        assertEquals(first.slices, readManifestOf(target).sliceCount)
        assertFalse(Files.exists(junkOne), "unusable leftovers are removed once the output verifies")
        assertFalse(Files.exists(junkTwo))
    }

    @Test
    fun `slice numbering stays contiguous when file timestamps are out of order`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-m/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val pipeline = pipeline(root)
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-m", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-m/chapter")
        val manifest = readManifestOf(target)
        manifest.images.map { target.resolve(it.name) }.reversed().forEachIndexed { index, file ->
            Files.setLastModifiedTime(file, FileTime.fromMillis(1_600_000_000_000 + index * 1_000))
        }

        // Timestamps are irrelevant to freshness and integrity alike.
        val unchanged = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-m", "chapter") }
        assertEquals(SliceStatus.SKIPPED_UNCHANGED, unchanged.status, unchanged.error)

        writePages(downloads, listOf(1500, 1500))
        val second = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline).slice(it, "s/manga-m", "chapter") }
        assertEquals(SliceStatus.DONE, second.status, second.error)

        val names = readManifestOf(target).images.map { it.name }
        assertEquals((1..names.size).map { it.toString().padStart(4, '0') + ".jpg" }, names)
        assertEquals(
            names,
            Files
                .list(target)
                .use { it.toList() }
                .map { it.fileName.toString() }
                .filter { it.endsWith(".jpg") }
                .sorted(),
        )
    }

    @Test
    fun `a commit interrupted between the two renames restores the previous output`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-n/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline(root)).slice(it, "s/manga-n", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-n/chapter")
        val slicesBefore = Files.list(target).use { it.toList() }.associate { it.fileName.toString() to sha256(it) }
        val stateDir = root.resolve("s/manga-n").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
        val store = SliceStateStore()
        val backup = stateDir.resolve("${SlicePipeline.PREVIOUS_PREFIX}2-crash")
        copyTree(target, backup)
        // The interrupted commit left the new output half in place: the manifest is there, a slice is not.
        Files.deleteIfExists(target.resolve("0001.jpg"))
        store.write(
            stateFile,
            store.read(stateFile).copy(
                pendingPrevious = backup.fileName.toString(),
                lastAttempt = AttemptRecord("crash", "2026-01-01T00:00:00Z", state = SliceAttemptState.COMMITTING, seq = 2),
            ),
        )

        pipeline(root).recoverStateDirectory(stateDir)

        assertEquals(slicesBefore, Files.list(target).use { it.toList() }.associate { it.fileName.toString() to sha256(it) })
        val state = store.read(stateFile)
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)
        assertEquals("interrupted before the output was committed", state.lastAttempt?.error)
        assertEquals(first.attemptId, state.lastSuccess?.attemptId)
        assertNull(state.pendingPrevious, "a resolved commit must not stay pending")
        assertFalse(Files.exists(backup), "the restored backup is moved into place, not copied")
    }

    @Test
    fun `a crash after recording the backup but before the first rename keeps the committed output`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-p/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline(root)).slice(it, "s/manga-p", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-p/chapter")
        val slicesBefore = Files.list(target).use { it.toList() }.associate { it.fileName.toString() to sha256(it) }
        val stateDir = root.resolve("s/manga-p").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val stateFile = stateDir.resolve(SlicePipeline.STATE_FILE)
        val store = SliceStateStore()

        // The state names the backup the next step would have created, but the process died before the
        // rename, so that directory never existed and the committed output is still in place.
        val neverCreated = "${SlicePipeline.PREVIOUS_PREFIX}2-orphan"
        store.write(
            stateFile,
            store.read(stateFile).copy(
                pendingPrevious = neverCreated,
                lastAttempt =
                    AttemptRecord(
                        "orphan",
                        "2026-01-01T00:00:00Z",
                        state = SliceAttemptState.COMMITTING,
                        seq = 2,
                    ),
            ),
        )

        pipeline(root).recoverStateDirectory(stateDir)

        val state = store.read(stateFile)
        assertNull(state.pendingPrevious, "a pending name that never became a backup must be cleared")
        assertFalse(Files.exists(stateDir.resolve(neverCreated)), "recovery must not invent a backup directory")
        assertEquals(first.attemptId, state.lastSuccess?.attemptId)
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)
        assertEquals("interrupted before the output was committed", state.lastAttempt?.error)
        assertEquals(slicesBefore, Files.list(target).use { it.toList() }.associate { it.fileName.toString() to sha256(it) })

        // The cleared state must not disturb the next run: the output still verifies and is reused.
        val second = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline(root)).slice(it, "s/manga-p", "chapter") }
        assertEquals(SliceStatus.SKIPPED_UNCHANGED, second.status, second.error)
        assertEquals(first.attemptId, second.attemptId)
    }

    @Test
    fun `a commit whose rollback fails reports a recovery problem and keeps every directory`(
        @TempDir tmp: Path,
    ) {
        val downloads = tmp.resolve("downloads/manga-q/chapter")
        writePages(downloads, listOf(1500))
        val root = tmp.resolve("slices")
        val first = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(pipeline(root)).slice(it, "s/manga-q", "chapter") }
        assertEquals(SliceStatus.DONE, first.status)

        val target = root.resolve("s/manga-q/chapter")
        val oldSlices = Files.list(target).use { it.toList() }.filter { it.fileName.toString().endsWith(".jpg") }
        val oldHashes = oldSlices.associate { it.fileName.toString() to sha256(it) }
        // A stray slice makes the backup unusable, so the rollback cannot put the old output back.
        Files.writeString(target.resolve("9999.jpg"), "stray")

        val injected = SlicePipeline(root, config, commitCheck = { "injected post-commit verification failure" })
        val bad = ChapterSource.open(downloads, null)!!.use { ChapterSlicerCall(injected).slice(it, "s/manga-q", "chapter") }

        assertEquals(SliceStatus.FAILED, bad.status)
        val error = bad.error ?: ""
        assertTrue(error.contains(SlicePipeline.RECOVERY_PROBLEM), "the failure must name the recovery problem: $error")
        assertTrue(error.contains("backup"), error)

        val stateDir = root.resolve("s/manga-q").resolve(SlicePipeline.WORK_DIR).resolve("7")
        val state = SliceStateStore().read(stateDir.resolve(SlicePipeline.STATE_FILE))
        val pending = state.pendingPrevious
        assertNotNull(pending, "an unrecovered backup must stay recorded in the state")
        assertEquals(first.attemptId, state.lastSuccess?.attemptId, "a failed commit must not replace the last success")
        assertEquals(SliceAttemptState.FAILED, state.lastAttempt?.state)

        val backup = stateDir.resolve(pending!!)
        assertTrue(Files.isDirectory(backup), "the old output must be kept, not deleted, when it cannot be restored")
        assertEquals(oldHashes, oldHashes.keys.associateWith { sha256(backup.resolve(it)) })
        assertTrue(Files.isRegularFile(target.resolve(SlicePipeline.MANIFEST)), "the new output stays for inspection")
        assertTrue(
            Files
                .list(stateDir)
                .use { it.toList() }
                .none { it.fileName.toString().startsWith(SlicePipeline.TRASH_PREFIX) },
            "nothing may be discarded while the previous output is unresolved",
        )
    }

    private fun readManifestOf(dir: Path): SliceManifest =
        SliceStateStore.DEFAULT_JSON.decodeFromString(SliceManifest.serializer(), Files.readString(dir.resolve(SlicePipeline.MANIFEST)))
}

/** Thin adapter that spares every test from repeating the pipeline call shape. */
private class ChapterSlicerCall(
    private val pipeline: SlicePipeline,
) {
    fun slice(
        source: ChapterSource,
        mangaFolder: String,
        chapterFolder: String,
    ): SliceReport = pipeline.slice(7, 7, mangaFolder, chapterFolder, source)
}
