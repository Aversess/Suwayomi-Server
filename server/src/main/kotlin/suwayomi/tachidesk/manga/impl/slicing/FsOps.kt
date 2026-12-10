package suwayomi.tachidesk.manga.impl.slicing

import io.github.oshai.kotlinlogging.KotlinLogging
import java.nio.file.AccessDeniedException
import java.nio.file.FileSystemException
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.StandardCopyOption
import java.util.Comparator
import java.util.UUID

private val logger = KotlinLogging.logger {}

/**
 * Filesystem primitives with the Windows behaviour measured in S1 baked in: a directory rename fails
 * with `AccessDeniedException` while a handle is briefly open (antivirus, indexer, the UI), so renames
 * are retried with bounded backoff instead of failing the attempt.
 */
internal object FsOps {
    private const val RENAME_ATTEMPTS = 6
    private const val FIRST_BACKOFF_MS = 50L

    /** Renames [source] to [target], replacing an existing empty-or-absent [target]. */
    fun move(
        source: Path,
        target: Path,
    ) {
        Files.createDirectories(target.parent)
        var backoff = FIRST_BACKOFF_MS
        var last: Exception? = null
        repeat(RENAME_ATTEMPTS) { attempt ->
            try {
                Files.move(source, target)
                return
            } catch (e: AccessDeniedException) {
                last = e
            } catch (e: FileSystemException) {
                // Windows reports a busy directory as "access denied"; anything else is retried only
                // if a competing handle is the likely cause, then surfaces unchanged.
                if (e.reason?.contains("denied", ignoreCase = true) != true) throw e
                last = e
            }
            logger.debug { "rename ${source.fileName} -> ${target.fileName} busy, retry ${attempt + 1}" }
            Thread.sleep(backoff)
            backoff *= 2
        }
        throw last ?: IllegalStateException("could not rename $source to $target")
    }

    /** Replaces [target] with [source] atomically where the filesystem supports it. */
    fun moveReplacing(
        source: Path,
        target: Path,
    ) {
        runCatching {
            Files.move(source, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING)
        }.getOrElse {
            Files.move(source, target, StandardCopyOption.REPLACE_EXISTING)
        }
    }

    /**
     * Removes [path] by renaming it to a `trash-*` sibling first, then deleting. The rename is atomic,
     * so an interrupted removal leaves a directory no recovery ever treats as a backup, and a
     * half-deleted tree never sits under a name that would be restored.
     */
    fun discard(
        path: Path,
        trashPrefix: String,
    ) {
        if (!Files.exists(path)) return
        val trash = path.resolveSibling("$trashPrefix${UUID.randomUUID().toString().take(8)}-${path.fileName}")
        try {
            Files.move(path, trash)
        } catch (e: Exception) {
            logger.warn(e) { "could not move $path aside, leaving it for the next run" }
            return
        }
        deleteRecursively(trash)
    }

    /** Best-effort recursive delete; a leftover directory is cleaned up by the next run. */
    fun deleteRecursively(path: Path) {
        if (!Files.exists(path)) return
        runCatching {
            Files.walk(path).use { stream ->
                stream.sorted(Comparator.reverseOrder()).forEach { Files.deleteIfExists(it) }
            }
        }.onFailure { logger.warn(it) { "could not delete $path, leaving it for the next run" } }
    }
}
