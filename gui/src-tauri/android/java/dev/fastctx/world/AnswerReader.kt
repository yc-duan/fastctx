package dev.fastctx.world

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import app.tauri.plugin.Invoke
import java.util.Locale

/** One reader for the foreground activity. Plugin calls and engine callbacks meet on the UI thread. */
class AnswerReader(private val context: Context) {
    private val main = Handler(Looper.getMainLooper())
    private var latest = 0L
    private var engine: TextToSpeech? = null
    private var pending: Invoke? = null

    fun change(invoke: Invoke) {
        val request = invoke.getArgs().getJSONObject("request")
        val serial = request.getLong("serial")
        if (serial <= latest) { invoke.resolve(); return }
        latest = serial
        finish()
        val text = request.optString("text")
        if (text.isBlank()) { invoke.resolve(); return }
        pending = invoke
        val language = Locale.forLanguageTag(request.getString("language"))
        try {
            engine = TextToSpeech(context.applicationContext) { status ->
                main.post {
                    if (pending === invoke) try {
                        check(status == TextToSpeech.SUCCESS) { "TTS engine unavailable" }
                        speak(invoke, text, language)
                    } catch (e: Exception) { finish(e.message ?: "TTS error") }
                }
            }
        } catch (e: Exception) { finish(e.message ?: "TTS error") }
    }

    private fun speak(invoke: Invoke, text: String, language: Locale) {
        val tts = checkNotNull(engine)
        val voice = tts.voices.orEmpty().filter {
            it.locale.language == language.language && !it.isNetworkConnectionRequired &&
                TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED !in it.features.orEmpty()
        }.maxByOrNull { (if (it.locale.country == language.country) 10000 else 0) + it.quality }
        check(voice != null && tts.setVoice(voice) == TextToSpeech.SUCCESS) { "No installed offline voice for " + language.displayLanguage }
        var at = 0
        var current = ""
        fun next() {
            if (at >= text.length) { finish(); return }
            val end = speechEnd(text, at, TextToSpeech.getMaxSpeechInputLength())
            current = end.toString()
            val result = tts.speak(text.substring(at, end), TextToSpeech.QUEUE_FLUSH, null, current)
            at = end
            if (result == TextToSpeech.ERROR) finish("TTS playback failed")
        }
        tts.setOnUtteranceProgressListener(object : UtteranceProgressListener() {
            override fun onStart(id: String?) {}
            override fun onDone(id: String?) { main.post { if (pending === invoke && id == current) next() } }
            @Deprecated("Android compatibility")
            override fun onError(id: String?) { main.post { if (pending === invoke && id == current) finish("TTS playback failed") } }
            override fun onStop(id: String?, interrupted: Boolean) { main.post { if (pending === invoke && id == current) finish() } }
        })
        next()
    }

    fun finish(error: String? = null) {
        val waiter = pending
        pending = null
        engine?.stop()
        engine?.shutdown()
        engine = null
        if (error == null) waiter?.resolve() else waiter?.reject(error)
    }
}

/** Android counts UTF-16 code units. Prefer a nearby sentence end and keep surrogate pairs together. */
internal fun speechEnd(text: String, start: Int, limit: Int): Int {
    val end = minOf(start + minOf(limit, 1800), text.length)
    if (end == text.length) return end
    for (i in end - 1 downTo start + (end - start) / 2) {
        if (text[i] in "。！？.!?；;\n") return i + 1
    }
    return if (text[end - 1].isHighSurrogate()) end - 1 else end
}
