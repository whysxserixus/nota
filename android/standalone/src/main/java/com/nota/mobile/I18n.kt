package com.nota.mobile

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.util.Locale

object I18n {
    val CODES = listOf("uk", "en", "ru")
    val CHOICES get() = listOf("" to tr("Системна"), "uk" to "Українська", "en" to "English", "ru" to "Русский")

    private val prefs get() = App.context.getSharedPreferences("nota", Context.MODE_PRIVATE)

    var selected by mutableStateOf(runCatching { prefs.getString("language", "") ?: "" }.getOrDefault("").takeIf { it in CODES } ?: "")
        private set

    val lang: String get() = selected.ifEmpty { Locale.getDefault().language.let { if (it in CODES) it else "en" } }

    val locale: Locale get() = Locale.forLanguageTag(lang)

    fun set(code: String) {
        val value = code.takeIf { it in CODES } ?: ""
        prefs.edit().putString("language", value).apply()
        selected = value
        Engine.language(lang)
    }

    internal fun index(): Int = CODES.indexOf(lang)
}

fun tr(text: String, vararg args: Pair<String, Any?>): String {
    val i = I18n.index()
    var out = if (i <= 0) text else T[text]?.getOrNull(i - 1) ?: text
    for ((name, value) in args) out = out.replace("{$name}", value.toString())
    return out
}

fun plural(n: Int, one: String, few: String, many: String): String {
    val d = n % 10
    val h = n % 100
    val slavic = when {
        d == 1 && h != 11 -> 0
        d in 2..4 && h !in 12..14 -> 1
        else -> 2
    }
    val forms = P[one]?.getOrNull(I18n.index() - 1) ?: return listOf(one, few, many)[slavic]
    return if (I18n.lang == "en") forms[if (n == 1) 0 else 1] else forms[slavic]
}

private fun e(uk: String, en: String, ru: String) = uk to arrayOf(en, ru)

private val P: Map<String, Array<List<String>>> = mapOf(
    "трек" to arrayOf(listOf("track", "tracks"), listOf("трек", "трека", "треков")),
    "хвилина музики" to arrayOf(listOf("minute of music", "minutes of music"), listOf("минута музыки", "минуты музыки", "минут музыки")),
    "прослуховування" to arrayOf(listOf("play", "plays"), listOf("прослушивание", "прослушивания", "прослушиваний")),
    "різний трек" to arrayOf(listOf("different track", "different tracks"), listOf("разный трек", "разных трека", "разных треков")),
    "виконавець" to arrayOf(listOf("artist", "artists"), listOf("исполнитель", "исполнителя", "исполнителей")),
    "новий виконавець" to arrayOf(listOf("new artist", "new artists"), listOf("новый исполнитель", "новых исполнителя", "новых исполнителей")),
    "раз" to arrayOf(listOf("time", "times"), listOf("раз", "раза", "раз")),
    "день" to arrayOf(listOf("day", "days"), listOf("день", "дня", "дней")),
)

private val T: Map<String, Array<String>> = mapOf(
    e("Системна", "System default", "Системный"),
    e("Мова", "Language", "Язык"),
    e("Телефон не спарений з ПК", "The phone isn't paired with a PC", "Телефон не сопряжён с ПК"),
    e("Не вдалося підключитись", "Couldn't connect", "Не удалось подключиться"),
    e("Де грати", "Play on", "Где играть"),
    e("Цей телефон", "This phone", "Этот телефон"),
    e("Грає тут", "Playing here", "Играет здесь"),
    e(
        "Код {code} – якщо на ПК такий самий, натисни там «Дозволити»",
        "Code {code} – if the PC shows the same, press “Allow” there",
        "Код {code} – если на ПК такой же, нажми там «Разрешить»",
    ),
    e("Підключаюсь…", "Connecting…", "Подключаюсь…"),
    e("Nota на ПК", "Nota on PC", "Nota на ПК"),
    e("Перше підключення – ПК спитає дозвіл", "First connection – the PC will ask for permission", "Первое подключение – ПК спросит разрешение"),
    e("Шукаю ПК з Nota в мережі…", "Looking for a PC with Nota on the network…", "Ищу ПК с Nota в сети…"),
    e(
        "ПК з Nota не знайдено. Nota на ПК має бути запущена, а телефон – у тій самій Wi-Fi.",
        "No PC with Nota found. Nota must be running on the PC and the phone must be on the same Wi-Fi.",
        "ПК с Nota не найден. Nota на ПК должна быть запущена, а телефон – в той же Wi-Fi.",
    ),
    e("Шукати ще раз", "Search again", "Искать ещё раз"),
    e("ПК відповів {code}", "PC replied {code}", "ПК ответил {code}"),
    e("ПК не дав ключ", "The PC didn't provide a key", "ПК не выдал ключ"),
    e("немає зв'язку з ПК", "no connection to the PC", "нет связи с ПК"),
    e(
        "ПК відключив цей телефон – підключись знову в «Де грати»",
        "The PC disconnected this phone – connect again in “Play on”",
        "ПК отключил этот телефон – подключись снова в «Где играть»",
    ),
    e("ПК має бути в локальній мережі", "The PC must be on the local network", "ПК должен быть в локальной сети"),
    e("Керування ПК", "PC control", "Управление ПК"),
    e("Nota – керування ПК", "Nota – PC control", "Nota – управление ПК"),
    e("Кнопки гучності керують ПК", "Volume buttons control the PC", "Кнопки громкости управляют ПК"),
    e("на ПК", "on PC", "на ПК"),
    e("ПК · {volume}%", "PC · {volume}%", "ПК · {volume}%"),
    e("YouTube Music не відповідає", "YouTube Music isn't responding", "YouTube Music не отвечает"),
    e("YouTube Music не відповів", "YouTube Music didn't respond", "YouTube Music не ответил"),
    e("YouTube Music не відповів. Перевір вхід і з'єднання.", "YouTube Music didn't respond. Check your sign-in and connection.", "YouTube Music не ответил. Проверь вход и соединение."),
    e("Немає відповіді", "No response", "Нет ответа"),
    e("Не вдалося завантажити", "Couldn't load", "Не удалось загрузить"),
    e("Спробувати ще раз", "Try again", "Попробовать ещё раз"),
    e("Завантажую…", "Loading…", "Загрузка…"),
    e("Нові релізи", "New releases", "Новые релизы"),
    e("Нове від {artist}", "New from {artist}", "Новое от {artist}"),
    e("Нові релізи твоїх виконавців: {n}", "New releases from your artists: {n}", "Новые релизы твоих исполнителей: {n}"),
    e("Не дочекались дозволу на сторінці Last.fm", "Timed out waiting for access on the Last.fm page", "Не дождались разрешения на странице Last.fm"),
    e("Увімкнути", "Play", "Включить"),
    e("Ще", "More", "Ещё"),
    e("Пауза або відтворення", "Play or pause", "Пауза или воспроизведение"),
    e("Пауза / відтворення", "Play / pause", "Пауза / воспроизведение"),
    e("Попередній", "Previous", "Предыдущий"),
    e("Попередній / на початок", "Previous / restart", "Предыдущий / в начало"),
    e("Наступний", "Next", "Следующий"),
    e("Зупинити", "Stop", "Остановить"),
    e("Відтворення", "Playback", "Воспроизведение"),
    e("Нічого не грає", "Nothing playing", "Ничего не играет"),
    e("Реклама YouTube", "YouTube ad", "Реклама YouTube"),
    e("Обери трек", "Pick a track", "Выбери трек"),
    e("Закрити", "Close", "Закрыть"),
    e("Подобається", "Like", "Нравится"),
    e("Не подобається", "Dislike", "Не нравится"),
    e("Переклад тексту", "Translate lyrics", "Перевод текста"),
    e("Перемішати", "Shuffle", "Перемешать"),
    e("Повтор", "Repeat", "Повтор"),
    e("Текст", "Lyrics", "Текст"),
    e("Черга", "Queue", "Очередь"),
    e("Текст раніше на 0.5 с", "Lyrics 0.5 s earlier", "Текст раньше на 0.5 с"),
    e("Текст пізніше на 0.5 с", "Lyrics 0.5 s later", "Текст позже на 0.5 с"),
    e("{n} с", "{n} s", "{n} с"),
    e("{n} хв", "{n} min", "{n} мин"),
    e("Увімкни трек – і тут з'явиться текст", "Play a track and its lyrics will show up here", "Включи трек – и здесь появится текст"),
    e("Шукаю текст…", "Looking for lyrics…", "Ищу текст…"),
    e("Тексту для цього треку не знайшлося", "No lyrics found for this track", "Текст для этого трека не найден"),
    e("Інструментал – без слів", "Instrumental – no lyrics", "Инструментал – без слов"),
    e("Не вдалося завантажити текст", "Couldn't load lyrics", "Не удалось загрузить текст"),
    e("Для цього треку є лише текст без синхронізації.", "Only unsynced lyrics are available for this track.", "Для этого трека есть только текст без синхронизации."),
    e("Не вдалося перекласти", "Couldn't translate", "Не удалось перевести"),
    e("Пісня вже твоєю мовою", "The song is already in your language", "Песня уже на твоём языке"),
    e("Джерело тексту: {source}", "Lyrics source: {source}", "Источник текста: {source}"),
    e("До поточного рядка", "To current line", "К текущей строке"),
    e("Зберегти", "Save", "Сохранить"),
    e("Черга Nota – {date}", "Nota queue – {date}", "Очередь Nota – {date}"),
    e("Збережено плейлист «{title}»", "Saved playlist “{title}”", "Сохранён плейлист «{title}»"),
    e("Не вдалося зберегти – чи увійшов ти в Google?", "Couldn't save – are you signed in to Google?", "Не удалось сохранить – ты вошёл в Google?"),
    e("Очистити", "Clear", "Очистить"),
    e("Черга порожня", "The queue is empty", "Очередь пуста"),
    e("Прибрати", "Remove", "Убрать"),
    e("Перетягнути", "Drag", "Перетащить"),
    e("Головна", "Home", "Главная"),
    e("Пошук", "Search", "Поиск"),
    e("Бібліотека", "Library", "Библиотека"),
    e("Статистика", "Stats", "Статистика"),
    e("Назад", "Back", "Назад"),
    e("Треки, виконавці, альбоми", "Songs, artists, albums", "Треки, исполнители, альбомы"),
    e("Налаштування", "Settings", "Настройки"),
    e("Прибрати з історії", "Remove from history", "Убрать из истории"),
    e("Готово – назад до Nota", "Done – back to Nota", "Готово – назад в Nota"),
    e("На ПК нова версія Nota – Налаштування → «Оновлення з ПК»", "A new Nota version is on the PC – Settings → “Update from PC”", "На ПК новая версия Nota – Настройки → «Обновление с ПК»"),
    e("Nota Mobile впала", "Nota Mobile crashed", "Nota Mobile упала"),
    e("Зроби скриншот для звіту про помилку, потім «Очистити».", "Take a screenshot for a bug report, then tap “Clear”.", "Сделай скриншот для отчёта об ошибке, потом «Очистить»."),
    e("Очистити й спробувати ще", "Clear and try again", "Очистить и попробовать ещё"),
    e("Мікс дня", "Daily mix", "Микс дня"),
    e("Улюблене впереміш зі схожим", "Favorites mixed with similar", "Любимое вперемешку с похожим"),
    e("Відкриття", "Discover", "Открытия"),
    e("Нове, схоже на те, що ти слухаєш", "New music like what you play", "Новое, похожее на то, что ты слушаешь"),
    e("Давно не слухав", "Long time no hear", "Давно не слушал"),
    e("Колись крутив часто, а тепер забув", "Once on repeat, now forgotten", "Раньше крутил часто, а теперь забыл"),
    e("Збираю «{title}»…", "Building “{title}”…", "Собираю «{title}»…"),
    e("Поки нічого не знайшлося – послухай ще трохи", "Nothing yet – listen a bit more", "Пока ничего не нашлось – послушай ещё немного"),
    e("Пісня", "Song", "Песня"),
    e("Грати наступним", "Play next", "Играть следующим"),
    e("В чергу", "Add to queue", "В очередь"),
    e("Радіо від треку", "Start radio", "Радио по треку"),
    e("Швидкий вибір", "Quick picks", "Быстрый выбор"),
    e("Твої мікси", "Your mixes", "Твои миксы"),
    e("Бо ти слухав «{title}»", "Because you listened to “{title}”", "Потому что ты слушал «{title}»"),
    e("Для тебе", "For you", "Для тебя"),
    e("Оновити", "Refresh", "Обновить"),
    e("Порожньо", "Empty", "Пусто"),
    e("YouTube Music не повернув рекомендацій.", "YouTube Music returned no recommendations.", "YouTube Music не вернул рекомендаций."),
    e("Нове від твоїх виконавців", "New from your artists", "Новое от твоих исполнителей"),
    e("Введи назву треку, виконавця чи альбому вгорі.", "Type a song, artist or album name above.", "Введи название трека, исполнителя или альбома вверху."),
    e("Треки", "Songs", "Треки"),
    e("Виконавці", "Artists", "Исполнители"),
    e("Альбоми", "Albums", "Альбомы"),
    e("Плейлисти", "Playlists", "Плейлисты"),
    e("Нічого не знайшлося", "Nothing found", "Ничего не нашлось"),
    e("Спробуй інший запит.", "Try a different search.", "Попробуй другой запрос."),
    e("Улюблені пісні", "Liked songs", "Любимые песни"),
    e("Підписки", "Subscriptions", "Подписки"),
    e("Історія", "History", "История"),
    e("Створи або збережи плейлист у YouTube Music.", "Create or save a playlist in YouTube Music.", "Создай или сохрани плейлист в YouTube Music."),
    e("Збережи альбом у бібліотеку в YouTube Music.", "Save an album to your library in YouTube Music.", "Сохрани альбом в библиотеку YouTube Music."),
    e("Тут з'являться виконавці треків з твоєї бібліотеки.", "Artists from your library will show up here.", "Здесь появятся исполнители треков из твоей библиотеки."),
    e("Підпишись на виконавця в YouTube Music.", "Subscribe to an artist in YouTube Music.", "Подпишись на исполнителя в YouTube Music."),
    e("Потрібен вхід у Google", "Google sign-in required", "Нужен вход в Google"),
    e(
        "Тут будуть твої плейлисти, улюблені пісні, альбоми, виконавці й історія з YouTube Music.",
        "Your playlists, liked songs, albums, artists and history from YouTube Music will be here.",
        "Здесь будут твои плейлисты, любимые песни, альбомы, исполнители и история из YouTube Music.",
    ),
    e("Увійти", "Sign in", "Войти"),
    e("Улюблені треки", "Liked songs", "Любимые треки"),
    e("Автоплейлист", "Auto playlist", "Автоплейлист"),
    e("Тут порожньо", "Nothing here", "Здесь пусто"),
    e("Лайкни трек – і він з'явиться тут.", "Like a track and it will show up here.", "Лайкни трек – и он появится здесь."),
    e("Слухати", "Play", "Слушать"),
    e("Історія порожня", "History is empty", "История пуста"),
    e("Тут з'являться треки, які ти слухав у YouTube Music.", "Tracks you played in YouTube Music will show up here.", "Здесь появятся треки, которые ты слушал в YouTube Music."),
    e("Альбом", "Album", "Альбом"),
    e("Плейлист", "Playlist", "Плейлист"),
    e("Виконавець", "Artist", "Исполнитель"),
    e("Можливо, цей список видно лише після входу в акаунт.", "This list may only be visible after signing in.", "Возможно, этот список виден только после входа в аккаунт."),
    e("7 днів", "7 days", "7 дней"),
    e("30 днів", "30 days", "30 дней"),
    e("Рік", "Year", "Год"),
    e("Весь час", "All time", "Всё время"),
    e("Підсумок місяця", "Month recap", "Итоги месяца"),
    e("Року", "Year recap", "Итоги года"),
    e("Ще нічого не пораховано", "Nothing counted yet", "Ещё ничего не посчитано"),
    e("Трек зараховується, коли пограв 30 секунд або половину.", "A play counts after 30 seconds or half the track.", "Трек засчитывается, если отыграл 30 секунд или половину."),
    e("Статистика зберігається лише на ПК.", "Stats are stored only on the PC.", "Статистика хранится только на ПК."),
    e("Статистика зберігається лише на цьому телефоні.", "Stats are stored only on this phone.", "Статистика хранится только на этом телефоне."),
    e("Рахуємо з {date}.", "Counting since {date}.", "Считаем с {date}."),
    e("Топ виконавців", "Top artists", "Топ исполнителей"),
    e("Топ треків", "Top tracks", "Топ треков"),
    e("Коли ти слухаєш", "When you listen", "Когда ты слушаешь"),
    e("Найбільше – о {h}:00", "Peak at {h}:00", "Больше всего – в {h}:00"),
    e("Цей місяць", "This month", "Этот месяц"),
    e("Цей рік", "This year", "Этот год"),
    e("{year} рік", "{year}", "{year} год"),
    e("стільки ж, як минулим роком", "same as last year", "столько же, сколько в прошлом году"),
    e("стільки ж, як минулим місяцем", "same as last month", "столько же, сколько в прошлом месяце"),
    e("{n} % порівняно з минулим роком", "{n}% vs last year", "{n} % по сравнению с прошлым годом"),
    e("{n} % порівняно з минулим місяцем", "{n}% vs last month", "{n} % по сравнению с прошлым месяцем"),
    e("Найбільше музики – о {h}:00.", "You listen most at {h}:00.", "Больше всего музыки – в {h}:00."),
    e("Ранкова пташка", "Early bird", "Ранняя пташка"),
    e("День починається з музики.", "Your day starts with music.", "День начинается с музыки."),
    e("Денний слухач", "Daytime listener", "Дневной слушатель"),
    e("Музика – фон для справ і дороги.", "Music is the soundtrack to work and commutes.", "Музыка – фон для дел и дороги."),
    e("Вечірній слухач", "Evening listener", "Вечерний слушатель"),
    e("Музика – щоб видихнути після дня.", "Music to unwind after the day.", "Музыка – чтобы выдохнуть после дня."),
    e("Нічна сова", "Night owl", "Ночная сова"),
    e("Найкраща музика – коли всі сплять.", "The best music plays when everyone's asleep.", "Лучшая музыка – когда все спят."),
    e(
        "У цьому періоді ще нічого не слухали. Трек зараховується після 30 секунд або половини.",
        "Nothing played in this period yet. A play counts after 30 seconds or half the track.",
        "В этом периоде ещё ничего не слушали. Трек засчитывается после 30 секунд или половины.",
    ),
    e("Твій підсумок", "Your recap", "Твои итоги"),
    e("Твій виконавець", "Your artist", "Твой исполнитель"),
    e("Твій топ-5", "Your top 5", "Твой топ-5"),
    e("Слухати топ", "Play top tracks", "Слушать топ"),
    e("Малюю…", "Creating image…", "Рисую…"),
    e("Поділитися", "Share", "Поделиться"),
    e("Не вдалося зробити картинку", "Couldn't create the image", "Не удалось сделать картинку"),
    e("Факти", "Facts", "Факты"),
    e("хвилин {date} – найактивніший день", "minutes on {date} – your busiest day", "минут {date} – самый активный день"),
    e("поспіль з музикою", "in a row with music", "подряд с музыкой"),
    e("Хто ти як слухач", "Your listener type", "Какой ты слушатель"),
    e("Поділитися підсумком", "Share recap", "Поделиться итогами"),
    e("МІЙ ПІДСУМОК У NOTA", "MY NOTA RECAP", "МОИ ИТОГИ В NOTA"),
    e("ГОЛОВНИЙ ВИКОНАВЕЦЬ", "TOP ARTIST", "ГЛАВНЫЙ ИСПОЛНИТЕЛЬ"),
    e("ТОП-5 ТРЕКІВ", "TOP 5 TRACKS", "ТОП-5 ТРЕКОВ"),
    e("ХТО Я ЯК СЛУХАЧ", "MY LISTENER TYPE", "КАКОЙ Я СЛУШАТЕЛЬ"),
    e("Звук грає на ПК, телефон – пульт", "Sound plays on the PC, the phone is a remote", "Звук играет на ПК, телефон – пульт"),
    e("Звук грає на цьому телефоні. ПК з Nota в мережі знаходиться сам.", "Sound plays on this phone. A PC with Nota on the network is found automatically.", "Звук играет на этом телефоне. ПК с Nota в сети находится сам."),
    e("Вибрати", "Choose", "Выбрать"),
    e("Оновлення з ПК", "Update from PC", "Обновление с ПК"),
    e("Завантажую… {p} %", "Downloading… {p}%", "Скачиваю… {p} %"),
    e("ПК не відповів – Nota на ПК має бути запущена в тій самій Wi-Fi мережі.", "The PC didn't respond – Nota must be running on a PC on the same Wi-Fi.", "ПК не ответил – Nota на ПК должна быть запущена в той же Wi-Fi сети."),
    e("На ПК нова версія Nota ({mb} МБ). Дані й вхід лишаться.", "A new Nota version is on the PC ({mb} MB). Data and sign-in stay.", "На ПК новая версия Nota ({mb} МБ). Данные и вход сохранятся."),
    e("Стоїть та сама версія, що й на ПК.", "Same version as on the PC.", "Стоит та же версия, что и на ПК."),
    e("Перевіряю ПК…", "Checking the PC…", "Проверяю ПК…"),
    e("Не вдалося завантажити з ПК", "Couldn't download from the PC", "Не удалось скачать с ПК"),
    e("Дозволь Nota встановлювати застосунки й натисни «Оновити зараз» ще раз", "Allow Nota to install apps and tap “Update now” again", "Разреши Nota устанавливать приложения и нажми «Обновить сейчас» ещё раз"),
    e("Оновити зараз", "Update now", "Обновить сейчас"),
    e("Рядок тексту в плеєрі", "Lyrics line in the player", "Строка текста в плеере"),
    e("Поточний рядок пісні замість виконавця в плеєрі шторки й екрана блокування.", "Show the current lyric line instead of the artist in the notification and lock screen player.", "Текущая строка песни вместо исполнителя в плеере шторки и экрана блокировки."),
    e("Звук на ПК", "Sound on PC", "Звук на ПК"),
    e("Звук", "Sound", "Звук"),
    e("Вирівнювати гучність", "Normalize volume", "Выравнивать громкость"),
    e("Тихі й гучні треки звучать на одному рівні.", "Quiet and loud tracks play at the same level.", "Тихие и громкие треки звучат на одном уровне."),
    e("Еквалайзер", "Equalizer", "Эквалайзер"),
    e("Вимкнено", "Off", "Выкл."),
    e("Більше басів", "More bass", "Больше басов"),
    e("Голос", "Vocals", "Голос"),
    e("Плавний перехід між треками", "Crossfade", "Плавный переход между треками"),
    e("Кінець треку стихає, наступний наростає – без різких стиків.", "The end of a track fades out as the next fades in – no abrupt cuts.", "Конец трека стихает, следующий нарастает – без резких стыков."),
    e("Продовжувати при підключенні", "Resume on reconnect", "Продолжать при подключении"),
    e("Висмикнув AUX чи вимкнув Bluetooth – пауза; підключив знову – грає далі з того ж місця.", "Unplug AUX or disconnect Bluetooth and playback pauses; reconnect and it picks up where it left off.", "Выдернул AUX или выключил Bluetooth – пауза; подключил снова – играет дальше с того же места."),
    e("У браузері відкрилась сторінка Last.fm – натисни «Allow access» і повернись сюди.", "The Last.fm page opened in the browser – tap “Allow access” and come back here.", "В браузере открылась страница Last.fm – нажми «Allow access» и вернись сюда."),
    e("Підключено: {user} – скробли й «Зараз слухає», коли грає телефон.", "Connected: {user} – scrobbles and “Now playing” while the phone plays.", "Подключено: {user} – скробблы и «Сейчас слушает», когда играет телефон."),
    e("Скроблінг і «Зараз слухає», коли грає телефон (на ПК – окремо, у налаштуваннях Nota).", "Scrobbling and “Now playing” while the phone plays (on the PC – separately, in Nota settings).", "Скробблинг и «Сейчас слушает», когда играет телефон (на ПК – отдельно, в настройках Nota)."),
    e("Відключити", "Disconnect", "Отключить"),
    e("Підключити", "Connect", "Подключить"),
    e("Last.fm не відповів", "Last.fm didn't respond", "Last.fm не ответил"),
    e("Вхід у Google", "Google sign-in", "Вход в Google"),
    e("Ти увійшов – бібліотека й лайки працюють.", "You're signed in – library and likes work.", "Ты вошёл – библиотека и лайки работают."),
    e(
        "Щоб грати тут, увійди в Google на цьому телефоні – окремим входом, не копією сесії з ПК.",
        "To play here, sign in to Google on this phone – a separate sign-in, not a copy of the PC session.",
        "Чтобы играть здесь, войди в Google на этом телефоне – отдельным входом, не копией сессии с ПК.",
    ),
    e("Увійти знову", "Sign in again", "Войти снова"),
    e("Робота у фоні", "Background activity", "Работа в фоне"),
    e(
        "Телефон може зупиняти Nota з вимкненим екраном. Дозволь не обмежувати її – музика й керування ПК не обриватимуться.",
        "The phone may stop Nota when the screen is off. Allow unrestricted use so music and PC control don't cut out.",
        "Телефон может останавливать Nota с выключенным экраном. Разреши не ограничивать её – музыка и управление ПК не будут обрываться.",
    ),
    e("Дозволити", "Allow", "Разрешить"),
)
