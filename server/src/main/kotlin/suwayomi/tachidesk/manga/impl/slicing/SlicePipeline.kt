package suwayomi.tachidesk.manga.impl.slicing

import io.github.oshai.kotlinlogging.KotlinLogging
import kotlinx.serialization.json.Json
import suwayomi.tachidesk.slicing.ImageSlicer
import suwayomi.tachidesk.slicing.Jpeg
import suwayomi.tachidesk.slicing.RowAnalyzer
import suwayomi.tachidesk.slicing.SliceConfig
import suwayomi.tachidesk.slicing.SlicePlan
import suwayomi.tachidesk.slicing.SlicePlanner
import suwayomi.tachidesk.slicing.openRowSource
import java.nio.file.Files
import java.nio.file.Path
import java.time.Instant
import java.util.UUID

private val logger = KotlinLogging.logger {}

/**
 * Slices one chapter into a folder of JPEGs under [outputRoot] and commits it only when every slice
 * has been written and verified.
 *
 * The layout mirrors the download tree (`<source>/<manga>/<chapter>/`) and keeps working data in a
 * hidden `.slicing` directory beside it:
 *
 * ```
 * <outputRoot>/<source>/<manga>/<chapter>/             committed slices + manifest.json
 * <outputRoot>/<source>/<manga>/.slicing/<chapterId>/  state.json, staging-<attempt>, previous-<attempt>
 * ```
 *
 * A failed attempt never touches the committed directory: a new result is staged, validated and only
 * then renamed into place, and the old directory is renamed aside first so an interrupted commit can
 * always be rolled back on the next start.
 */
class SlicePipeline(
    private val outputRoot: Path,
    private val config: SliceConfig = SliceConfig(),
    private val slicer: ImageSlicer = ImageSlicer(DEFAULT_JPEG_QUALITY),
    private val stateStore: SliceStateStore = SliceStateStore(),
    private val now: () -> Instant = Instant::now,
    private val newAttemptId: () -> String = { UUID.randomUUID().toString().take(12) },
    /** Replaces the post-move deep verification so tests can inject a commit failure. */
    private val commitCheck: ((Path) -> String?)? = null,
) {
    private val json: Json = SliceStateStore.DEFAULT_JSON

    fun chapterTarget(
        mangaFolder: String,
        chapterFolder: String,
    ): Path = resolveInsideRoot("$mangaFolder/$chapterFolder")

    fun stateDirectory(
        mangaFolder: String,
        chapterId: Int,
    ): Path = resolveInsideRoot("$mangaFolder/$WORK_DIR").resolve(chapterId.toString())

    fun slice(
        mangaId: Int,
        chapterId: Int,
        mangaFolder: String,
        chapterFolder: String,
        source: ChapterSource,
    ): SliceReport {
        val target = chapterTarget(mangaFolder, chapterFolder)
        val stateDir = stateDirectory(mangaFolder, chapterId)
        val stateFile = stateDir.resolve(STATE_FILE)

        recoverStateDirectory(stateDir)

        var state =
            stateStore
                .read(stateFile)
                .copy(mangaFolder = mangaFolder, chapterFolder = chapterFolder)

        val pages = source.fingerprintPages()
        if (pages.isEmpty()) {
            val record = skippedRecord(state.lastAttempt, pages.size, "chapter has no usable images", state.attemptSeq)
            stateStore.write(stateFile, state.withAttempt(record))
            return SliceReport(mangaId, chapterId, SliceStatus.SKIPPED_NO_IMAGES, lastSuccess = state.lastSuccess)
        }
        val fingerprint = Fingerprint.of(pages)

        val lastSuccess = state.lastSuccess
        if (lastSuccess != null && lastSuccess.fingerprint == fingerprint && isOutputIntact(target, lastSuccess)) {
            val record = skippedRecord(state.lastAttempt, pages.size, "input unchanged", state.attemptSeq, lastSuccess.slices)
            stateStore.write(stateFile, state.withAttempt(record))
            return SliceReport(
                mangaId,
                chapterId,
                SliceStatus.SKIPPED_UNCHANGED,
                attemptId = lastSuccess.attemptId,
                pages = pages.size,
                slices = lastSuccess.slices,
                output = target.toString(),
                lastSuccess = lastSuccess,
            )
        }

        val attemptSeq = state.attemptSeq + 1
        val attemptId = newAttemptId()
        val staging = stateDir.resolve(stagingName(attemptSeq, attemptId))
        val startedAt = now().toString()
        state =
            state.copy(attemptSeq = attemptSeq).withAttempt(
                AttemptRecord(
                    attemptId = attemptId,
                    startedAt = startedAt,
                    state = SliceAttemptState.RUNNING,
                    seq = attemptSeq,
                    fingerprint = fingerprint,
                    pages = pages.size,
                ),
            )
        stateStore.write(stateFile, state)

        return try {
            Files.createDirectories(staging)
            val work = staging.resolve(WORK_PARTS)
            val pageFiles = preparePages(source, work)
            val pageHeights = LinkedHashMap<Int, Int>()
            val staged = ArrayList<Path>()
            pageFiles.forEachIndexed { pageIndex, pageFile ->
                val sourceWidth = Jpeg.headerSize(pageFile)[0]
                val analyzed =
                    openRowSource(pageFile, config.analysisColumnStride).use { rowSource ->
                        val strip = RowAnalyzer(config).analyze(rowSource)
                        SlicePlanner(config).plan(strip)
                    }
                // Analysis may run on a horizontally subsampled raster; row geometry is stride independent,
                // but the renderer crops from the full-resolution page.
                val plan =
                    if (analyzed.sourceWidth == sourceWidth) {
                        analyzed
                    } else {
                        SlicePlan(sourceWidth, analyzed.sourceHeight, analyzed.slices, analyzed.cuts, analyzed.totalCost)
                    }
                pageHeights[pageIndex] = plan.sourceHeight
                slicer.write(pageFile, plan, work.resolve("page-$pageIndex")).mapTo(staged) { it.file }
            }
            val manifest = flatten(staging, work, staged, pageHeights, attemptId, mangaId, chapterId, fingerprint, pages.size)
            writeManifest(staging.resolve(MANIFEST), manifest)
            validateStaging(staging, manifest, pageHeights)
            FsOps.deleteRecursively(work)

            state = state.withAttempt(state.lastAttempt!!.copy(state = SliceAttemptState.VALIDATED, slices = manifest.sliceCount))
            stateStore.write(stateFile, state)

            state = commit(target, staging, stateDir, attemptId, attemptSeq, state, stateFile, manifest)
            logger.info { "sliced chapter $mangaId/$chapterId: ${pages.size} pages -> ${manifest.sliceCount} slices" }
            SliceReport(
                mangaId,
                chapterId,
                SliceStatus.DONE,
                attemptId = attemptId,
                pages = pages.size,
                slices = manifest.sliceCount,
                output = target.toString(),
                lastSuccess = state.lastSuccess,
            )
        } catch (e: Throwable) {
            // A staging directory that reached VALIDATED holds a complete result, so a failed commit
            // leaves it for the next attempt (or for cleanup once the committed output verifies).
            // Anything earlier is unusable and is removed.
            if (state.lastAttempt?.state != SliceAttemptState.VALIDATED) FsOps.deleteRecursively(staging)
            // A failed commit has already recorded whether a backup is still unresolved; the state in
            // memory predates it, so the on-disk pending name is the accurate one to keep.
            state = state.copy(pendingPrevious = stateStore.read(stateFile).pendingPrevious)
            val failed =
                state.lastAttempt!!
                    .copy(
                        state = SliceAttemptState.FAILED,
                        finishedAt = now().toString(),
                        error = e.message ?: e::class.simpleName ?: "unknown error",
                    )
            stateStore.write(stateFile, state.withAttempt(failed))
            logger.warn(e) { "slicing chapter $mangaId/$chapterId failed, previous output kept" }
            SliceReport(
                mangaId,
                chapterId,
                SliceStatus.FAILED,
                attemptId = attemptId,
                pages = pages.size,
                error = failed.error,
                lastSuccess = state.lastSuccess,
            )
        }
    }

    /**
     * Brings one chapter's state directory back to a consistent state after a crash. A directory is
     * only treated as a complete commit when its whole tree verifies against its manifest; a missing
     * or inconsistent committed directory is replaced by the recorded backup, and no backup is ever
     * deleted while the committed output is unverified.
     */
    fun recoverStateDirectory(stateDir: Path) {
        if (!Files.isDirectory(stateDir)) return
        val stateFile = stateDir.resolve(STATE_FILE)
        var state = stateStore.read(stateFile)
        val target = committedPath(state)
        val names = Files.list(stateDir).use { stream -> stream.toList() }.map { it.fileName.toString() }
        // Newest backup wins: ordered by the explicit per-chapter sequence in its name, never by
        // filesystem timestamps, which a copy, an antivirus scan or a clock step can reorder.
        val backups =
            names
                .filter { it.startsWith(PREVIOUS_PREFIX) }
                .sortedWith(compareBy({ entrySeq(it, PREVIOUS_PREFIX) ?: Long.MIN_VALUE }, { it }))

        var problem: String? = null
        val targetProblem = target?.takeIf { Files.exists(it) }?.let { verifyTree(it, deep = false) }
        var committed = if (target != null && targetProblem == null) readManifest(target) else null
        if (target != null && committed == null) {
            val recorded = state.pendingPrevious?.takeIf { it in backups }
            val candidate = (recorded ?: backups.lastOrNull())?.let { stateDir.resolve(it) }
            if (candidate != null) {
                problem = restoreBackup(candidate, target, stateDir)
                if (problem == null) {
                    logger.info { "restored previous slice output for $target from ${candidate.fileName}" }
                    committed = readManifest(target)
                }
            } else if (targetProblem != null) {
                problem = "the committed output at ${target.fileName} did not verify: $targetProblem"
            }
        }

        // Staging, backups, aborted copies and trash are removed only once the committed output has
        // been verified. Each removal renames first (FsOps.discard), so an interruption never leaves a
        // half-deleted backup under a name recovery would restore.
        if (committed != null && target != null && verifyTree(target, deep = false) == null) {
            names
                .filter {
                    it.startsWith(STAGING_PREFIX) ||
                        it.startsWith(PREVIOUS_PREFIX) ||
                        it.startsWith(TRASH_PREFIX) ||
                        it.startsWith(ABORTED_PREFIX)
                }.forEach { FsOps.discard(stateDir.resolve(it), TRASH_PREFIX) }
            if (state.pendingPrevious != null) {
                state = state.copy(pendingPrevious = null)
                stateStore.write(stateFile, state)
            }
        }

        val attempt = state.lastAttempt ?: return
        if (attempt.state !in UNFINISHED_STATES) return
        state =
            if (committed != null && committed.attemptId == attempt.attemptId) {
                state.copy(
                    lastSuccess = successOf(committed),
                    lastAttempt =
                        attempt.copy(
                            state = SliceAttemptState.DONE,
                            finishedAt = now().toString(),
                            pages = committed.pages,
                            slices = committed.sliceCount,
                            error = null,
                        ),
                )
            } else {
                state.copy(
                    lastAttempt =
                        attempt.copy(
                            state = SliceAttemptState.FAILED,
                            finishedAt = now().toString(),
                            error = problem?.let { "$RECOVERY_PROBLEM$it" } ?: "interrupted before the output was committed",
                        ),
                )
            }
        stateStore.write(stateFile, state)
    }

    /**
     * Puts [backup] back at [target]. Returns null when the restored output verifies, otherwise a
     * description of what stopped it; every directory involved is kept either way.
     */
    private fun restoreBackup(
        backup: Path,
        target: Path,
        stateDir: Path,
    ): String? {
        // The backup is checked before anything is touched: a backup that cannot verify must never
        // replace a committed directory, and nothing is deleted either way.
        verifyTree(backup, deep = false)?.let { return "backup ${backup.fileName} is incomplete: $it" }
        if (Files.exists(target)) {
            moveAside(target, stateDir)?.let { return it }
        }
        try {
            FsOps.move(backup, target)
        } catch (e: Exception) {
            return "backup ${backup.fileName} could not be restored to ${target.fileName}: ${e.message ?: e::class.simpleName}"
        }
        val broken = verifyTree(target, deep = false)
        return if (broken == null) null else "restored backup ${backup.fileName} is incomplete: $broken"
    }

    /** Renames an unusable directory under [stateDir] out of the way; returns a problem or null. */
    private fun moveAside(
        path: Path,
        stateDir: Path,
    ): String? {
        val aside = stateDir.resolve("$ABORTED_PREFIX${UUID.randomUUID().toString().take(8)}")
        return try {
            FsOps.move(path, aside)
            null
        } catch (e: Exception) {
            "the unverified output at ${path.fileName} could not be moved aside: ${e.message ?: e::class.simpleName}"
        }
    }

    /** Removes staging/backup/trash leftovers; only called with a verified committed output on disk. */
    private fun pruneLeftovers(stateDir: Path) {
        if (!Files.isDirectory(stateDir)) return
        Files
            .list(stateDir)
            .use { stream -> stream.toList() }
            .forEach { entry ->
                val name = entry.fileName.toString()
                if (name.startsWith(STAGING_PREFIX) || name.startsWith(PREVIOUS_PREFIX) ||
                    name.startsWith(TRASH_PREFIX) || name.startsWith(ABORTED_PREFIX)
                ) {
                    FsOps.discard(entry, TRASH_PREFIX)
                }
            }
    }

    /** Recovers every chapter of every manga under [outputRoot]; returns the number of state dirs seen. */
    fun recoverAll(): Int {
        if (!Files.isDirectory(outputRoot)) return 0
        var seen = 0
        Files.walk(outputRoot, RECOVERY_DEPTH).use { stream ->
            stream
                .filter { Files.isDirectory(it) && it.fileName.toString() == WORK_DIR }
                .toList()
                .forEach { work ->
                    Files
                        .list(work)
                        .use { chapters ->
                            chapters.filter { Files.isDirectory(it) }.toList()
                        }.forEach {
                            seen++
                            runCatching { recoverStateDirectory(it) }
                                .onFailure { error -> logger.warn(error) { "could not recover $it" } }
                        }
                }
        }
        return seen
    }

    private fun preparePages(
        source: ChapterSource,
        work: Path,
    ): List<Path> {
        Files.createDirectories(work.resolve("src"))
        return when (source.format) {
            ChapterFormat.FOLDER -> {
                val folder = source.folder ?: error("folder chapter without a folder path")
                source.names.map { name ->
                    val file = folder.resolve(name)
                    check(Files.isRegularFile(file)) { "source page $name disappeared" }
                    Jpeg.headerSize(file) // fails the attempt before any writing when a page is unreadable
                    file
                }
            }

            ChapterFormat.CBZ -> {
                source.names.mapIndexed { index, name ->
                    val extension = name.substringAfterLast('.', "jpg").lowercase()
                    val file = work.resolve("src").resolve("${index.toString().padStart(4, '0')}.$extension")
                    source.open(index).use { input ->
                        Files.newOutputStream(file).use { output -> input.copyTo(output) }
                    }
                    Jpeg.headerSize(file)
                    file
                }
            }
        }
    }

    private fun flatten(
        staging: Path,
        work: Path,
        staged: List<Path>,
        pageHeights: Map<Int, Int>,
        attemptId: String,
        mangaId: Int,
        chapterId: Int,
        fingerprint: String,
        pageCount: Int,
    ): SliceManifest {
        val images = ArrayList<ManifestImage>(staged.size)
        val heightTotals = HashMap<Int, Int>()
        staged.forEachIndexed { index, file ->
            val page = pageOf(work, file)
            val name = "${(index + 1).toString().padStart(4, '0')}.jpg"
            val destination = staging.resolve(name)
            FsOps.move(file, destination)
            val size = Jpeg.headerSize(destination)
            heightTotals[page] = (heightTotals[page] ?: 0) + size[1]
            images +=
                ManifestImage(
                    name = name,
                    page = page,
                    width = size[0],
                    height = size[1],
                    bytes = Files.size(destination),
                    sha256 = sha256File(destination),
                )
        }
        pageHeights.forEach { (page, height) ->
            check(heightTotals[page] == height) {
                "page $page covers ${heightTotals[page]} of $height rows"
            }
        }
        return SliceManifest(
            attemptId = attemptId,
            mangaId = mangaId,
            chapterId = chapterId,
            fingerprint = fingerprint,
            createdAt = now().toString(),
            pages = pageCount,
            images = images,
        )
    }

    private fun pageOf(
        work: Path,
        file: Path,
    ): Int =
        file.parent.fileName
            .toString()
            .removePrefix("page-")
            .toInt()

    private fun validateStaging(
        staging: Path,
        manifest: SliceManifest,
        pageHeights: Map<Int, Int>,
    ) {
        check(manifest.images.isNotEmpty()) { "chapter produced no slices" }
        manifest.images.forEach { image ->
            val file = staging.resolve(image.name)
            check(Files.isRegularFile(file)) { "missing slice ${image.name}" }
            check(Files.size(file) == image.bytes && image.bytes > 0) { "slice ${image.name} has the wrong size" }
            val size = Jpeg.headerSize(file)
            check(size[0] == image.width && size[1] == image.height) { "slice ${image.name} changed dimensions" }
        }
        val covered = manifest.images.groupBy { it.page }.mapValues { entry -> entry.value.sumOf { it.height } }
        pageHeights.forEach { (page, height) ->
            check(covered[page] == height) { "page $page is covered for ${covered[page]} of $height rows" }
        }
        check(
            manifest.images
                .map { it.page }
                .zipWithNext()
                .all { (a, b) -> a <= b },
        ) { "slices are out of reading order" }
        val expected = manifest.images.indices.map { "${(it + 1).toString().padStart(4, '0')}.jpg" }
        check(manifest.images.map { it.name } == expected) { "slices are not numbered 0001..NNNN in order" }
    }

    private fun commit(
        target: Path,
        staging: Path,
        stateDir: Path,
        attemptId: String,
        attemptSeq: Long,
        state: SliceChapterState,
        stateFile: Path,
        manifest: SliceManifest,
    ): SliceChapterState {
        val previous = stateDir.resolve(previousName(attemptSeq, attemptId))
        val hadTarget = Files.exists(target)
        var current = state.withAttempt(state.lastAttempt!!.copy(state = SliceAttemptState.COMMITTING))
        // The backup's exact name is persisted before the first rename, so a crash between the two
        // renames is resolved from explicit metadata rather than by guessing among directories.
        if (hadTarget) current = current.copy(pendingPrevious = previous.fileName.toString())
        stateStore.write(stateFile, current)

        if (hadTarget) FsOps.move(target, previous)
        try {
            FsOps.move(staging, target)
            val problem = commitCheck?.invoke(target) ?: verifyTree(target, deep = true)
            if (problem != null) throw IllegalStateException("committed output failed verification: $problem")
        } catch (e: Throwable) {
            val problem = rollBack(target, previous, hadTarget, stateDir)
            if (problem != null) {
                // Everything stays on disk (backup, new output, pendingPrevious in state) and the
                // failure names the recovery problem, so this is never reported as a plain failure.
                stateStore.write(stateFile, current)
                throw IllegalStateException("commit failed (${e.message ?: e::class.simpleName}); $RECOVERY_PROBLEM$problem", e)
            }
            stateStore.write(stateFile, current.copy(pendingPrevious = null))
            throw e
        }

        // The new output verified, so the backup and any older leftovers can go.
        if (hadTarget) FsOps.discard(previous, TRASH_PREFIX)
        pruneLeftovers(stateDir)

        current =
            current.copy(
                pendingPrevious = null,
                lastSuccess = successOf(manifest),
                lastAttempt =
                    current.lastAttempt!!.copy(
                        state = SliceAttemptState.DONE,
                        finishedAt = now().toString(),
                        pages = manifest.pages,
                        slices = manifest.sliceCount,
                        error = null,
                    ),
            )
        stateStore.write(stateFile, current)
        return current
    }

    /** Restores the backup after a failed commit; returns a recovery problem description or null. */
    private fun rollBack(
        target: Path,
        previous: Path,
        hadTarget: Boolean,
        stateDir: Path,
    ): String? {
        if (!hadTarget) {
            // No previous output existed. A partially committed directory is kept aside, never
            // deleted, and its removal is left to the next verified commit.
            return if (Files.exists(target)) moveAside(target, stateDir) else null
        }
        return restoreBackup(previous, target, stateDir)
    }

    private fun skippedRecord(
        previous: AttemptRecord?,
        pages: Int,
        reason: String,
        seq: Long,
        slices: Int? = null,
    ): AttemptRecord {
        val timestamp = now().toString()
        return AttemptRecord(
            attemptId = newAttemptId(),
            startedAt = timestamp,
            finishedAt = timestamp,
            state = SliceAttemptState.SKIPPED,
            seq = seq,
            fingerprint = previous?.fingerprint,
            pages = pages,
            slices = slices,
            error = reason,
        )
    }

    private fun successOf(manifest: SliceManifest): SuccessRecord =
        SuccessRecord(
            attemptId = manifest.attemptId,
            fingerprint = manifest.fingerprint,
            completedAt = manifest.createdAt,
            pages = manifest.pages,
            slices = manifest.sliceCount,
        )

    private fun isOutputIntact(
        target: Path,
        success: SuccessRecord,
    ): Boolean {
        if (verifyTree(target, deep = false) != null) return false
        val manifest = readManifest(target) ?: return false
        return manifest.attemptId == success.attemptId && manifest.sliceCount == success.slices
    }

    /**
     * Checks the directory itself, not just the manifest inside it: manifest readable, names a
     * contiguous `0001..NNNN` sequence, every slice present with the recorded size, no stray slice
     * files, and with [deep] the recorded SHA-256 of every slice. Returns the first problem or null.
     */
    private fun verifyTree(
        dir: Path,
        deep: Boolean,
    ): String? {
        if (!Files.isDirectory(dir)) return "${dir.fileName} is not a directory"
        val manifest = readManifest(dir) ?: return "no readable $MANIFEST in ${dir.fileName}"
        if (manifest.images.isEmpty()) return "${dir.fileName} lists no slices"
        val names = manifest.images.map { it.name }
        val expected = names.indices.map { "${(it + 1).toString().padStart(4, '0')}.jpg" }
        if (names != expected) return "${dir.fileName} slice names are not a contiguous 0001..NNNN sequence"
        manifest.images.forEach { image ->
            val file = dir.resolve(image.name)
            if (!Files.isRegularFile(file)) return "missing slice ${image.name}"
            if (image.bytes <= 0 || Files.size(file) != image.bytes) return "slice ${image.name} has the wrong size"
            if (deep && sha256File(file) != image.sha256) return "slice ${image.name} content changed"
        }
        val inManifest = names.toSet()
        val stray =
            Files
                .list(dir)
                .use { stream -> stream.toList() }
                .map { it.fileName.toString() }
                .filter { it.endsWith(".jpg", ignoreCase = true) && it !in inManifest }
        if (stray.isNotEmpty()) return "${dir.fileName} holds unexpected slices ${stray.sorted()}"
        return null
    }

    private fun readManifest(target: Path): SliceManifest? {
        val file = target.resolve(MANIFEST)
        if (!Files.isRegularFile(file)) return null
        return runCatching { json.decodeFromString(SliceManifest.serializer(), Files.readString(file)) }.getOrNull()
    }

    private fun writeManifest(
        file: Path,
        manifest: SliceManifest,
    ) {
        Files.writeString(file, json.encodeToString(SliceManifest.serializer(), manifest))
    }

    private fun stagingName(
        seq: Long,
        attemptId: String,
    ): String = "$STAGING_PREFIX$seq-$attemptId"

    private fun previousName(
        seq: Long,
        attemptId: String,
    ): String = "$PREVIOUS_PREFIX$seq-$attemptId"

    /** Sequence encoded in a `prefix<seq>-<id>` directory name, or null for names without one. */
    private fun entrySeq(
        name: String,
        prefix: String,
    ): Long? = name.removePrefix(prefix).substringBefore('-').toLongOrNull()

    private fun committedPath(state: SliceChapterState): Path? {
        val manga = state.mangaFolder ?: return null
        val chapter = state.chapterFolder ?: return null
        return chapterTarget(manga, chapter)
    }

    private fun resolveInsideRoot(relative: String): Path {
        val path = outputRoot.resolve(relative).normalize()
        check(path.startsWith(outputRoot.normalize())) { "path escapes the slicer output root: $relative" }
        return path
    }

    companion object {
        const val DEFAULT_JPEG_QUALITY = 0.95f
        const val OUTPUT_DIR_NAME = "Facebook Ready"
        const val WORK_DIR = ".slicing"
        const val STAGING_PREFIX = "staging-"
        const val PREVIOUS_PREFIX = "previous-"
        const val ABORTED_PREFIX = "aborted-"
        const val TRASH_PREFIX = "trash-"

        /** Prefix of an error that says the previous output could not be put back after a failed commit. */
        const val RECOVERY_PROBLEM = "recovery problem: "
        const val STATE_FILE = "state.json"
        const val MANIFEST = "manifest.json"
        const val WORK_PARTS = ".work"
        private const val RECOVERY_DEPTH = 6
        private val UNFINISHED_STATES = setOf(SliceAttemptState.RUNNING, SliceAttemptState.VALIDATED, SliceAttemptState.COMMITTING)
    }
}
