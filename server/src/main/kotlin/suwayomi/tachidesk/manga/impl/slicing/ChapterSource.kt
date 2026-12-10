package suwayomi.tachidesk.manga.impl.slicing

import org.apache.commons.compress.archivers.zip.ZipFile
import java.io.InputStream
import java.nio.file.Files
import java.nio.file.Path
import java.security.MessageDigest

enum class ChapterFormat { FOLDER, CBZ }

/**
 * The pages of one downloaded chapter in reading order, streamed read-only from the chapter's own
 * download. The downloader's ordering rule (file name, ascending) is reused so a slice sequence keeps
 * the chapter's reading order, and no page is ever loaded whole into memory.
 */
class ChapterSource private constructor(
    val format: ChapterFormat,
    val names: List<String>,
    val folder: Path?,
    val archive: Path?,
    private val opener: (Int) -> InputStream,
    private val closeAction: () -> Unit,
) : AutoCloseable {
    val pageCount: Int get() = names.size

    fun open(index: Int): InputStream = opener(index)

    override fun close() = closeAction()

    /** Reads every page once, streaming, to produce the input fingerprint. */
    fun fingerprintPages(): List<SourcePage> =
        names.mapIndexed { index, name ->
            open(index).use { stream ->
                val digest = MessageDigest.getInstance("SHA-256")
                var size = 0L
                val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
                while (true) {
                    val read = stream.read(buffer)
                    if (read < 0) break
                    digest.update(buffer, 0, read)
                    size += read
                }
                SourcePage(name, size, digest.digest().toHex())
            }
        }

    companion object {
        private val IMAGE_EXTENSIONS =
            setOf("jpg", "jpeg", "png", "webp", "gif", "bmp", "avif", "jxl", "tif", "tiff")

        fun isImage(name: String): Boolean = name.substringAfterLast('.', "").lowercase() in IMAGE_EXTENSIONS

        /** Opens a folder chapter, or the archive, or null when the chapter has no readable download. */
        fun open(
            folder: Path?,
            cbz: Path?,
        ): ChapterSource? =
            when {
                cbz != null && Files.isRegularFile(cbz) -> openCbz(cbz)
                folder != null && Files.isDirectory(folder) -> openFolder(folder)
                else -> null
            }

        fun openFolder(folder: Path): ChapterSource? {
            val files =
                Files.list(folder).use { stream ->
                    stream
                        .filter { Files.isRegularFile(it) && isImage(it.fileName.toString()) }
                        .sorted(compareBy { it.fileName.toString() })
                        .toList()
                }
            if (files.isEmpty()) return null
            return ChapterSource(
                ChapterFormat.FOLDER,
                files.map { it.fileName.toString() },
                folder,
                null,
                { index -> Files.newInputStream(files[index]) },
                {},
            )
        }

        fun openCbz(cbz: Path): ChapterSource? {
            val zip = ZipFile.builder().setPath(cbz).get()
            val entries =
                zip.entries
                    .asSequence()
                    .filter { !it.isDirectory && isImage(it.name) }
                    .sortedBy { it.name }
                    .toList()
            if (entries.isEmpty()) {
                zip.close()
                return null
            }
            return ChapterSource(
                ChapterFormat.CBZ,
                entries.map { it.name },
                null,
                cbz,
                { index -> zip.getInputStream(entries[index]) },
                { zip.close() },
            )
        }
    }
}

/** Fingerprint of a chapter's input: one SHA-256 over the ordered (name, size, digest) triples. */
object Fingerprint {
    fun of(pages: List<SourcePage>): String {
        val digest = MessageDigest.getInstance("SHA-256")
        pages.forEach { page ->
            digest.update("${page.name}\u0000${page.size}\u0000${page.sha256}\n".toByteArray())
        }
        return digest.digest().toHex()
    }
}

fun ByteArray.toHex(): String = joinToString("") { "%02x".format(it) }

fun sha256File(path: Path): String {
    val digest = MessageDigest.getInstance("SHA-256")
    Files.newInputStream(path).use { stream ->
        val buffer = ByteArray(DEFAULT_BUFFER_SIZE)
        while (true) {
            val read = stream.read(buffer)
            if (read < 0) break
            digest.update(buffer, 0, read)
        }
    }
    return digest.digest().toHex()
}
