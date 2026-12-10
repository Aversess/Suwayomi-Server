package suwayomi.tachidesk.slicing

import org.w3c.dom.Node
import java.awt.Rectangle
import java.awt.image.BufferedImage
import java.io.File
import java.nio.file.Files
import java.nio.file.Path
import javax.imageio.IIOImage
import javax.imageio.ImageIO
import javax.imageio.ImageReader
import javax.imageio.ImageTypeSpecifier
import javax.imageio.ImageWriteParam
import javax.imageio.ImageWriter
import javax.imageio.metadata.IIOMetadata
import javax.imageio.metadata.IIOMetadataNode

internal object Jpeg {
    private const val FORMAT = "javax_imageio_jpeg_image_1.0"

    fun reader(): ImageReader {
        val readers = ImageIO.getImageReadersByFormatName("jpeg")
        while (readers.hasNext()) {
            val reader = readers.next()
            if (reader.javaClass.name.startsWith("com.twelvemonkeys")) return reader
        }
        throw IllegalStateException("TwelveMonkeys JPEG reader is not on the classpath")
    }

    fun writer(): ImageWriter {
        val writers = ImageIO.getImageWritersByFormatName("jpeg")
        while (writers.hasNext()) {
            val writer = writers.next()
            if (writer.javaClass.name.startsWith("com.twelvemonkeys")) return writer
        }
        throw IllegalStateException("TwelveMonkeys JPEG writer is not on the classpath")
    }

    fun writeParam(
        writer: ImageWriter,
        quality: Float,
    ): ImageWriteParam =
        writer.defaultWriteParam.apply {
            compressionMode = ImageWriteParam.MODE_EXPLICIT
            compressionQuality = quality
        }

    /** Forces 4:4:4 (no chroma subsampling) by rewriting the SOF component sampling factors. */
    fun metadata444(
        writer: ImageWriter,
        image: BufferedImage,
        param: ImageWriteParam,
    ): IIOMetadata {
        val metadata = writer.getDefaultImageMetadata(ImageTypeSpecifier(image), param)
        val root = metadata.getAsTree(FORMAT) as IIOMetadataNode
        val sof = sofNode(root) ?: throw IllegalStateException("JPEG metadata has no SOF node")
        var components = 0
        var node: Node? = sof.firstChild
        while (node != null) {
            if (node.nodeName == "componentSpec") {
                (node as IIOMetadataNode).setAttribute("HsamplingFactor", "1")
                node.setAttribute("VsamplingFactor", "1")
                components++
            }
            node = node.nextSibling
        }
        check(components in 1..3) { "unexpected JPEG component count $components" }
        metadata.setFromTree(FORMAT, root)
        return metadata
    }

    private fun sofNode(root: Node): IIOMetadataNode? {
        if (root.nodeName.equals("sof", ignoreCase = true)) return root as IIOMetadataNode
        var child = root.firstChild
        while (child != null) {
            sofNode(child)?.let { return it }
            child = child.nextSibling
        }
        return null
    }

    fun readSubsampled(
        path: Path,
        columnStride: Int,
    ): BufferedImage {
        val reader = reader()
        try {
            ImageIO.createImageInputStream(File(path.toString())).use { input ->
                reader.setInput(input, true, true)
                val param = reader.defaultReadParam
                param.setSourceSubsampling(columnStride, 1, 0, 0)
                return reader.read(0, param)
            }
        } finally {
            reader.dispose()
        }
    }

    /** Reads only the frame header, which is enough to validate a written slice's dimensions. */
    fun headerSize(path: Path): IntArray {
        val reader = reader()
        try {
            ImageIO.createImageInputStream(File(path.toString())).use { input ->
                reader.setInput(input, true, true)
                return intArrayOf(reader.getWidth(0), reader.getHeight(0))
            }
        } finally {
            reader.dispose()
        }
    }
}

/** Writes planned slices as 4:4:4 JPEG files in reading order, validating each output header. */
class ImageSlicer(
    private val quality: Float = 0.95f,
) {
    init {
        require(quality > 0f && quality <= 1f) { "quality must be in (0, 1]" }
    }

    fun write(
        source: Path,
        plan: SlicePlan,
        outDir: Path,
    ): List<SliceOutput> {
        Files.createDirectories(outDir)
        val created = ArrayList<Path>(plan.sliceCount)
        val reader = Jpeg.reader()
        val writer = Jpeg.writer()
        try {
            ImageIO.createImageInputStream(File(source.toString())).use { input ->
                reader.setInput(input, true, true)
                check(reader.getWidth(0) == plan.sourceWidth && reader.getHeight(0) == plan.sourceHeight) {
                    "plan is ${plan.sourceWidth}x${plan.sourceHeight}, source is ${reader.getWidth(0)}x${reader.getHeight(0)}"
                }
                val readParam = reader.defaultReadParam
                readParam.sourceRegion = Rectangle(0, 0, plan.sourceWidth, 1)
                val writeParam = Jpeg.writeParam(writer, quality)
                var metadata: IIOMetadata? = null
                val outputs = ArrayList<SliceOutput>(plan.sliceCount)

                for (slice in plan.slices) {
                    readParam.setSourceRegion(Rectangle(0, slice.sourceY, plan.sourceWidth, slice.height))
                    val image = reader.read(0, readParam)
                    if (metadata == null) metadata = Jpeg.metadata444(writer, image, writeParam)
                    val file = outDir.resolve(fileName(slice))
                    created.add(file)
                    ImageIO.createImageOutputStream(File(file.toString())).use { out ->
                        writer.output = out
                        writer.write(null, IIOImage(image, null, metadata), writeParam)
                    }
                    val size = Jpeg.headerSize(file)
                    check(size[0] == plan.sourceWidth && size[1] == slice.height) {
                        "slice ${slice.index} written as ${size[0]}x${size[1]}, expected ${plan.sourceWidth}x${slice.height}"
                    }
                    outputs += SliceOutput(slice.index, file, slice.sourceY, slice.height, Files.size(file))
                }
                return outputs
            }
        } catch (e: Throwable) {
            created.forEach { runCatching { Files.deleteIfExists(it) } }
            throw e
        } finally {
            reader.dispose()
            writer.dispose()
        }
    }

    /** In-memory slices as views of the source pixels; used to prove exact coverage. */
    fun crop(
        source: BufferedImage,
        plan: SlicePlan,
    ): List<BufferedImage> {
        check(source.width == plan.sourceWidth && source.height == plan.sourceHeight) {
            "plan is ${plan.sourceWidth}x${plan.sourceHeight}, image is ${source.width}x${source.height}"
        }
        return plan.slices.map { source.getSubimage(0, it.sourceY, source.width, it.height) }
    }

    private fun fileName(slice: Slice): String = "${(slice.index + 1).toString().padStart(3, '0')}.jpg"
}

data class SliceOutput(
    val index: Int,
    val file: Path,
    val sourceY: Int,
    val height: Int,
    val bytes: Long,
)
