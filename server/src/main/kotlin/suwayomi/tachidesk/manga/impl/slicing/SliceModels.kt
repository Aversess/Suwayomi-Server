package suwayomi.tachidesk.manga.impl.slicing

import kotlinx.serialization.Serializable

/** Lifecycle of one processing attempt. Only [DONE] means "the chapter has complete, validated output". */
enum class SliceAttemptState {
    RUNNING,
    VALIDATED,
    COMMITTING,
    DONE,
    FAILED,

    /** Input unchanged, or no usable images: nothing was written and nothing failed. */
    SKIPPED,
}

/** What a caller gets back for a chapter. */
enum class SliceStatus {
    /** Every page was sliced, validated and committed. */
    DONE,

    /** Nothing was written; a previous successful output (if any) is untouched. */
    FAILED,

    /** Input fingerprint matched the last success and its output is still valid. */
    SKIPPED_UNCHANGED,

    /** The chapter has no usable images, so there is nothing to slice. */
    SKIPPED_NO_IMAGES,

    /** The chapter has never been downloaded. */
    SKIPPED_NOT_DOWNLOADED,
}

/** One source page as read from the chapter, before slicing. */
data class SourcePage(
    val name: String,
    val size: Long,
    val sha256: String,
)

/** One committed output file, addressed by its position in the chapter's reading order. */
@Serializable
data class ManifestImage(
    val name: String,
    val page: Int,
    val width: Int,
    val height: Int,
    val bytes: Long,
    val sha256: String,
)

/**
 * Written inside a chapter's output directory only after every slice has been verified. Its presence
 * with a matching attempt id is the commit marker: a directory that holds it is a complete result.
 */
@Serializable
data class SliceManifest(
    val attemptId: String,
    val mangaId: Int,
    val chapterId: Int,
    val fingerprint: String,
    val createdAt: String,
    val pages: Int,
    val images: List<ManifestImage>,
) {
    val sliceCount: Int get() = images.size
}

/** Last successful result. Survives later failed attempts, so the UI can still show good output. */
@Serializable
data class SuccessRecord(
    val attemptId: String,
    val fingerprint: String,
    val completedAt: String,
    val pages: Int,
    val slices: Int,
)

/** The most recent attempt, whatever it produced. */
@Serializable
data class AttemptRecord(
    val attemptId: String,
    val startedAt: String,
    val finishedAt: String? = null,
    val state: SliceAttemptState,
    /** Per-chapter sequence number; orders attempts and their directories without trusting names or timestamps. */
    val seq: Long = 0,
    val fingerprint: String? = null,
    val pages: Int? = null,
    val slices: Int? = null,
    val error: String? = null,
)

/** Persisted per chapter: the current attempt and the last known good result are separate fields. */
@Serializable
data class SliceChapterState(
    val mangaFolder: String? = null,
    val chapterFolder: String? = null,
    /** Highest attempt sequence issued for this chapter; the next attempt uses `attemptSeq + 1`. */
    val attemptSeq: Long = 0,
    /** Name of the backup directory created by an in-flight commit, recorded before the first rename. */
    val pendingPrevious: String? = null,
    val lastSuccess: SuccessRecord? = null,
    val lastAttempt: AttemptRecord? = null,
) {
    fun withAttempt(record: AttemptRecord): SliceChapterState = copy(lastAttempt = record)
}

/** Outcome of slicing one chapter. */
data class SliceReport(
    val mangaId: Int,
    val chapterId: Int,
    val status: SliceStatus,
    val attemptId: String? = null,
    val pages: Int = 0,
    val slices: Int = 0,
    val output: String? = null,
    val error: String? = null,
    val lastSuccess: SuccessRecord? = null,
)
