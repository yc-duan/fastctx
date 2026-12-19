package dev.fastctx.world

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import android.util.Base64
import android.util.Size
import androidx.activity.result.ActivityResult
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/** Only the document provider chosen by the user can supply a stream.
 *  The WebView gets an opaque reference and no filesystem path. */
object PickedDocuments {
    private val selected = ConcurrentHashMap<String, Uri>()
    private val worker = Executors.newSingleThreadExecutor()

    fun picker(images: Boolean): Intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
        .addCategory(Intent.CATEGORY_OPENABLE)
        .setType(if (images) "image/*" else "*/*")
        .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)

    fun complete(invoke: Invoke, result: ActivityResult) {
        val uris = linkedSetOf<Uri>()
        if (result.resultCode == Activity.RESULT_OK) {
            result.data?.data?.let { uris.add(it) }
            result.data?.clipData?.let { clip ->
                for (index in 0 until clip.itemCount) clip.getItemAt(index).uri?.let { uris.add(it) }
            }
        }
        worker.execute {
            try {
                val files = JSONArray()
                for (uri in uris) files.put(describe(uri))
                invoke.resolve(JSObject().put("files", files))
            } catch (error: Exception) { invoke.reject(error.toString()) }
        }
    }

    private fun describe(uri: Uri): JSONObject {
        val resolver = WorldRuntime.context.contentResolver
        val mime = resolver.getType(uri) ?: ""
        var name: String? = null
        var bytes: Long? = null
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val label = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                val size = cursor.getColumnIndex(OpenableColumns.SIZE)
                if (label >= 0) name = cursor.getString(label)
                if (size >= 0 && !cursor.isNull(size)) bytes = cursor.getLong(size)
            }
        }
        val key = UUID.randomUUID().toString()
        selected[key] = uri
        val file = JSONObject().put("document", key).put("name", name ?: "file")
            .put("size", bytes?.coerceAtLeast(0L) ?: 0L).put("type", mime)
        if (mime.startsWith("image/") && Build.VERSION.SDK_INT >= 29) {
            try {
                val small = resolver.loadThumbnail(uri, Size(260, 220), null)
                val out = ByteArrayOutputStream()
                try {
                    if (small.compress(android.graphics.Bitmap.CompressFormat.JPEG, 84, out) && out.size() <= 65536) {
                        file.put("preview", "data:image/jpeg;base64," + Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP))
                    }
                } finally { small.recycle() }
            } catch (_: Exception) {
                // Providers without thumbnails still supply their originals.
            }
        }
        return file
    }

    fun open(key: String): Int {
        val uri = selected[key] ?: throw IOException("Select the document again")
        val file = WorldRuntime.context.contentResolver.openFileDescriptor(uri, "r")
            ?: throw IOException("The document provider could not open the file")
        return file.use { it.detachFd() }
    }

    fun clear() = selected.clear()
}
