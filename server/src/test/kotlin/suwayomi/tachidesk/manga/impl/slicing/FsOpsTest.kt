package suwayomi.tachidesk.manga.impl.slicing

import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.io.TempDir
import java.nio.file.Files
import java.nio.file.Path

/**
 * The filesystem primitives the slicing storage is built on, exercised on the platform the job
 * runs on (NTFS on the Windows workflow, ext4/overlayfs here). Each case is deterministic on both.
 */
class FsOpsTest {
    @Test
    fun `move renames a directory and leaves the source gone`(
        @TempDir tmp: Path,
    ) {
        val source = Files.createDirectories(tmp.resolve("source/nested"))
        Files.writeString(source.resolve("page.txt"), "x")
        val target = tmp.resolve("target")

        FsOps.move(tmp.resolve("source"), target)

        assertFalse(Files.exists(tmp.resolve("source")))
        assertEquals("x", Files.readString(target.resolve("nested/page.txt")))
    }

    @Test
    fun `move refuses to replace a non-empty directory and changes nothing`(
        @TempDir tmp: Path,
    ) {
        val source = Files.createDirectories(tmp.resolve("source"))
        Files.writeString(source.resolve("new.txt"), "new")
        val target = Files.createDirectories(tmp.resolve("target"))
        Files.writeString(target.resolve("old.txt"), "old")

        assertThrows(Exception::class.java) { FsOps.move(source, target) }

        assertEquals("new", Files.readString(source.resolve("new.txt")), "the source must survive a refused move")
        assertEquals("old", Files.readString(target.resolve("old.txt")), "the target must survive a refused move")
    }

    @Test
    fun `discard removes a directory tree and leaves no trash behind`(
        @TempDir tmp: Path,
    ) {
        val doomed = Files.createDirectories(tmp.resolve("previous-1-abc/nested"))
        Files.writeString(doomed.resolve("0001.jpg"), "x")

        FsOps.discard(doomed, SlicePipeline.TRASH_PREFIX)

        assertFalse(Files.exists(doomed))
        val leftovers = Files.list(tmp).use { it.toList() }.map { it.fileName.toString() }
        assertTrue(leftovers.none { it.startsWith(SlicePipeline.TRASH_PREFIX) }, "trash must not survive a completed discard: $leftovers")
    }

    @Test
    fun `discard of a missing path does nothing`(
        @TempDir tmp: Path,
    ) {
        FsOps.discard(tmp.resolve("absent"), SlicePipeline.TRASH_PREFIX)

        assertTrue(Files.list(tmp).use { it.toList() }.isEmpty())
    }

    @Test
    fun `deleteRecursively removes nested trees and tolerates a missing path`(
        @TempDir tmp: Path,
    ) {
        val tree = Files.createDirectories(tmp.resolve("a/b/c"))
        Files.writeString(tree.resolve("file"), "x")
        FsOps.deleteRecursively(tmp.resolve("a"))
        assertFalse(Files.exists(tmp.resolve("a")))

        FsOps.deleteRecursively(tmp.resolve("a"))
    }
}
