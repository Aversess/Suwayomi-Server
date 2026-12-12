package suwayomi.tachidesk.manga.impl.slicing

import io.github.oshai.kotlinlogging.KotlinLogging
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import suwayomi.tachidesk.manga.impl.util.getChapterCbzPath
import suwayomi.tachidesk.manga.impl.util.getChapterDownloadPath
import suwayomi.tachidesk.manga.impl.util.getMangaDownloadDir
import suwayomi.tachidesk.server.ApplicationDirs
import suwayomi.tachidesk.server.serverConfig
import uy.kohesive.injekt.injectLazy
import java.io.File
import java.nio.file.Path
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import kotlin.io.path.Path

private val logger = KotlinLogging.logger {}

/**
 * Turns a finished chapter download into a folder of correctly sized WebUI JPEGs.
 *
 * Slicing runs after the chapter is committed as downloaded, on one background worker, so the
 * download queue is never delayed by it. The chapter's own download (folder or CBZ) is only ever read.
 */
object ChapterSlicer {
    private val applicationDirs: ApplicationDirs by injectLazy()

    /** One job at a time: a 40,000 px page needs its heap to itself. */
    private val worker =
        Executors
            .newSingleThreadExecutor { runnable ->
                Thread(runnable, "chapter-slicer").apply { isDaemon = true }
            }.asCoroutineDispatcher()

    private val scope = CoroutineScope(SupervisorJob() + worker)
    private val inFlight = ConcurrentHashMap.newKeySet<String>()
    private val recoveryMutex = Mutex()

    internal var pipelineOverride: SlicePipeline? = null

    private val pipeline: SlicePipeline
        get() =
            pipelineOverride
                ?: SlicePipeline(Path(applicationDirs.downloadsRoot).resolve(SlicePipeline.OUTPUT_DIR_NAME))

    /** Queues a downloaded chapter for slicing. Repeat calls for a chapter already queued are ignored. */
    fun onChapterDownloaded(
        mangaId: Int,
        chapterId: Int,
    ) {
        if (!serverConfig.sliceImages.value) return
        val key = "$mangaId-$chapterId"
        if (!inFlight.add(key)) return
        scope.launch {
            try {
                sliceIfEnabled(mangaId, chapterId)
            } catch (e: Throwable) {
                logger.error(e) { "unexpected slicer failure for chapter $mangaId/$chapterId" }
            } finally {
                inFlight.remove(key)
            }
        }
    }

    /** Slices only when the download setting is on; returns null otherwise so nothing is read or written. */
    suspend fun sliceIfEnabled(
        mangaId: Int,
        chapterId: Int,
    ): SliceReport? {
        if (!serverConfig.sliceImages.value) return null
        return slice(mangaId, chapterId)
    }

    /** Slices one chapter. Safe to call directly; it does its own recovery and duplicate check. */
    suspend fun slice(
        mangaId: Int,
        chapterId: Int,
    ): SliceReport {
        val mangaDir = File(getMangaDownloadDir(mangaId))
        val chapterFolder = File(getChapterDownloadPath(mangaId, chapterId))
        val cbz = File(getChapterCbzPath(mangaId, chapterId))

        val source = ChapterSource.open(chapterFolder.toPath(), cbz.toPath())
        if (source == null) {
            logger.debug { "chapter $mangaId/$chapterId has no downloaded images, not slicing" }
            return SliceReport(mangaId, chapterId, SliceStatus.SKIPPED_NOT_DOWNLOADED)
        }
        val mangaFolder = relativeToDownloads(mangaDir)
        return source.use {
            pipeline.slice(
                mangaId = mangaId,
                chapterId = chapterId,
                mangaFolder = mangaFolder,
                chapterFolder = chapterFolder.name,
                source = source,
            )
        }
    }

    /** Rolls back or finalizes any attempt that was interrupted while the server was down. */
    suspend fun recover() {
        recoveryMutex.withLock {
            runCatching { pipeline.recoverAll() }
                .onSuccess { if (it > 0) logger.info { "checked $it chapter slice records for interrupted attempts" } }
                .onFailure { logger.warn(it) { "slicer recovery failed" } }
        }
    }

    private fun relativeToDownloads(mangaDir: File): String {
        val root = File(applicationDirs.downloadsRoot).toPath().toAbsolutePath().normalize()
        val path = mangaDir.toPath().toAbsolutePath().normalize()
        if (!path.startsWith(root)) return mangaDir.name
        return path.subpath(root.nameCount, path.nameCount).joinToString("/")
    }
}
