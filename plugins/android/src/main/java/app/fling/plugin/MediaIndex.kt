package app.fling.plugin

import android.Manifest
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import androidx.core.content.ContextCompat

/**
 * Read-only MediaStore index used by the "Send photos/videos" sheet.
 *
 * Only metadata is returned; file bytes are streamed by the Rust core from the
 * content URI, never through the JS bridge.
 *
 * Not compiled in this repository (no Android SDK available).
 */
class MediaIndex(private val context: Context) {

    data class Item(
        val uri: String,
        val name: String,
        val size: Long,
        val mimeType: String,
        val modifiedUnix: Long,
    )

    enum class Kind(val mimeFilter: String, val permission: String) {
        Images("image/", Manifest.permission.READ_MEDIA_IMAGES),
        Video("video/", Manifest.permission.READ_MEDIA_VIDEO),
        Audio("audio/", Manifest.permission.READ_MEDIA_AUDIO),
    }

    fun hasPermission(kind: Kind): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return ContextCompat.checkSelfPermission(
                context,
                Manifest.permission.READ_EXTERNAL_STORAGE,
            ) == PackageManager.PERMISSION_GRANTED
        }
        return ContextCompat.checkSelfPermission(context, kind.permission) ==
            PackageManager.PERMISSION_GRANTED
    }

    /**
     * Newest first. [limit] caps the page; [offset] pages through results.
     * Returns an empty list when permission is missing — callers should request
     * it rather than surfacing an error.
     */
    fun query(kind: Kind, limit: Int = 200, offset: Int = 0): List<Item> {
        if (!hasPermission(kind)) return emptyList()
        val collection = when (kind) {
            Kind.Images -> MediaStore.Images.Media.EXTERNAL_CONTENT_URI
            Kind.Video -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI
            Kind.Audio -> MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
        }
        val projection = arrayOf(
            MediaStore.MediaColumns._ID,
            MediaStore.MediaColumns.DISPLAY_NAME,
            MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.MIME_TYPE,
            MediaStore.MediaColumns.DATE_MODIFIED,
        )
        val selection = "${MediaStore.MediaColumns.MIME_TYPE} LIKE ?"
        val args = arrayOf("${kind.mimeFilter}%")
        val order = "${MediaStore.MediaColumns.DATE_MODIFIED} DESC"
        val items = ArrayList<Item>(limit)

        context.contentResolver.query(
            collection,
            projection,
            selection,
            args,
            "$order LIMIT $limit OFFSET $offset",
        )?.use { cursor ->
            while (cursor.moveToNext() && items.size < limit) {
                val id = cursor.getLong(0)
                val uri: Uri = ContentUris.withAppendedId(collection, id)
                items += Item(
                    uri = uri.toString(),
                    name = cursor.getString(1) ?: "file-$id",
                    size = cursor.getLong(2),
                    mimeType = cursor.getString(3) ?: "application/octet-stream",
                    modifiedUnix = cursor.getLong(4),
                )
            }
        }
        return items
    }
}
