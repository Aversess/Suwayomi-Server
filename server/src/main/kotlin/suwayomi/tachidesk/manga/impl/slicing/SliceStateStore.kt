package suwayomi.tachidesk.manga.impl.slicing

import io.github.oshai.kotlinlogging.KotlinLogging
import kotlinx.serialization.json.Json
import java.nio.file.Files
import java.nio.file.Path

private val logger = KotlinLogging.logger {}

/** Reads and writes the per-chapter attempt state. A torn or unreadable file is treated as absent. */
class SliceStateStore(
    private val json: Json = DEFAULT_JSON,
) {
    fun read(file: Path): SliceChapterState {
        if (!Files.isRegularFile(file)) return SliceChapterState()
        return runCatching {
            json.decodeFromString(SliceChapterState.serializer(), Files.readString(file))
        }.getOrElse {
            logger.warn(it) { "unreadable slicer state $file, starting from an empty record" }
            SliceChapterState()
        }
    }

    fun write(
        file: Path,
        state: SliceChapterState,
    ) {
        Files.createDirectories(file.parent)
        val tmp = file.resolveSibling("${file.fileName}.tmp")
        Files.writeString(tmp, json.encodeToString(SliceChapterState.serializer(), state))
        FsOps.moveReplacing(tmp, file)
    }

    companion object {
        val DEFAULT_JSON =
            Json {
                prettyPrint = true
                ignoreUnknownKeys = true
                encodeDefaults = true
            }
    }
}
