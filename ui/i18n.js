"use strict";

(() => {
  const LANGS = ["uk", "en", "ru"];
  const LOCALES = { uk: "uk-UA", en: "en-US", ru: "ru-RU" };
  const COLUMN = { en: 0, ru: 1 };

  const D = {
    "Тут немає треків, які можна ввімкнути": ["Nothing playable here", "Здесь нет треков, которые можно включить"],
    "Синхронізація між пристроями": ["Sync across devices", "Синхронизация между устройствами"],
    "Nota на іншому пристрої продовжить з того ж треку й місця. Той самий ключ на всіх пристроях – створи тут, а на решті скануй QR або встав ключ": ["Nota on another device picks up the same track and spot. Use one key on every device – create it here, then scan the QR or paste the key on the others", "Nota на другом устройстве продолжит с того же трека и места. Один ключ на всех устройствах – создай здесь, а на остальных сканируй QR или вставь ключ"],
    "Створити ключ": ["Create key", "Создать ключ"],
    "Створити новий": ["Create new", "Создать новый"],
    "Ввести ключ": ["Enter key", "Ввести ключ"],
    "Застосувати": ["Apply", "Применить"],
    "Вимкнути": ["Turn off", "Выключить"],
    "Встав ключ з іншого пристрою": ["Paste the key from another device", "Вставь ключ с другого устройства"],
    "QR ключа синхронізації": ["Sync key QR code", "QR ключа синхронизации"],
    "Скопіювати ключ": ["Copy the key", "Скопировать ключ"],
    "Ключ скопійовано": ["Key copied", "Ключ скопирован"],
    "Синхронізацію ввімкнено": ["Sync turned on", "Синхронизация включена"],
    "Синхронізацію вимкнено": ["Sync turned off", "Синхронизация выключена"],
    "Зіграє наступним": ["Playing next", "Будет следующим"],
    "Додано в чергу": ["Added to queue", "Добавлено в очередь"],
    "Черга заповнена – більше не влізе": ["The queue is full – nothing more fits", "Очередь заполнена – больше не поместится"],
    "Черга заповнена – додано {n} з {total}": ["The queue is full – added {n} of {total}", "Очередь заполнена – добавлено {n} из {total}"],
    "Трек недоступний – пропускаю": ["Track unavailable – skipping", "Трек недоступен – пропускаю"],
    "Не вдалося відтворити – перевір мережу": ["Couldn't play – check your connection", "Не удалось воспроизвести – проверь сеть"],
    "Немає зв'язку з YouTube Music – пробую знову": ["No connection to YouTube Music – retrying", "Нет связи с YouTube Music – пробую снова"],
    "Сесія Last.fm більше не дійсна – підключи Last.fm знову": ["Your Last.fm session has expired – connect Last.fm again", "Сессия Last.fm больше не действительна – подключи Last.fm снова"],
    "Додано в «Улюблені треки»": ["Added to Liked songs", "Добавлено в «Любимые треки»"],
    "Улюблені треки": ["Liked songs", "Любимые треки"],
    "Подобається": ["Like", "Нравится"],
    "Не подобається": ["Dislike", "Не нравится"],
    "Уже в цьому плейлисті": ["Already in this playlist", "Уже в этом плейлисте"],
    "Створено плейлист «{title}»": ["Created playlist “{title}”", "Создан плейлист «{title}»"],
    "Додано в «{title}»": ["Added to “{title}”", "Добавлено в «{title}»"],
    "Уже є в «{title}»": ["Already in “{title}”", "Уже есть в «{title}»"],
    "Назва плейлиста": ["Playlist name", "Название плейлиста"],
    "Назва нового плейлиста": ["New playlist name", "Название нового плейлиста"],
    "Створити": ["Create", "Создать"],
    "Додати в плейлист": ["Add to playlist", "Добавить в плейлист"],
    "Плейлисти зберігаються в акаунті YouTube Music – щоб додавати в них треки, увійди.": ["Playlists live in your YouTube Music account – sign in to add tracks to them.", "Плейлисты хранятся в аккаунте YouTube Music – войди, чтобы добавлять в них треки."],
    "Новий плейлист": ["New playlist", "Новый плейлист"],
    "Приватний, з цим треком": ["Private, with this track", "Приватный, с этим треком"],
    "Радіо як плейлист": ["Radio as a playlist", "Радио как плейлист"],
    "40 схожих треків у новий приватний плейлист": ["40 similar tracks in a new private playlist", "40 похожих треков в новый приватный плейлист"],
    "Збираю радіо…": ["Building radio…", "Собираю радио…"],
    "Радіо: {title}": ["Radio: {title}", "Радио: {title}"],
    "Уже є тут": ["Already here", "Уже здесь"],
    "Своїх плейлистів ще немає – створи перший.": ["No playlists yet – create your first one.", "Своих плейлистов пока нет – создай первый."],
    "Не вдалося завантажити плейлисти": ["Couldn't load playlists", "Не удалось загрузить плейлисты"],
    "Прибрати з бібліотеки": ["Remove from library", "Убрать из библиотеки"],
    "Додати в бібліотеку": ["Save to library", "Сохранить в библиотеку"],
    "Бібліотека зберігається в акаунті YouTube Music – щоб додавати в неї альбоми й плейлисти, увійди.": ["Your library lives in your YouTube Music account – sign in to add albums and playlists.", "Библиотека хранится в аккаунте YouTube Music – войди, чтобы добавлять альбомы и плейлисты."],
    "Альбом додано в бібліотеку": ["Album saved to library", "Альбом сохранён в библиотеку"],
    "Плейлист додано в бібліотеку": ["Playlist saved to library", "Плейлист сохранён в библиотеку"],
    "Прибрано з бібліотеки": ["Removed from library", "Убрано из библиотеки"],
    "Сторінка пісні": ["Song page", "Страница песни"],
    "Грати наступним": ["Play next", "Играть следующим"],
    "Додати в чергу": ["Add to queue", "Добавить в очередь"],
    "Увімкнути": ["Play", "Включить"],
    "Пісня": ["Song", "Песня"],
    "Завантажую…": ["Loading…", "Загрузка…"],
    "Потрібен вхід у Google": ["Google sign-in required", "Нужен вход в Google"],
    "Увійти": ["Sign in", "Войти"],
    "Не вдалося завантажити": ["Couldn't load", "Не удалось загрузить"],
    "Спробувати ще раз": ["Try again", "Попробовать ещё раз"],
    "Перемішати": ["Shuffle", "Перемешать"],
    "Слухати": ["Play", "Слушать"],
    "Порожньо": ["Empty", "Пусто"],
    "Тут порожньо": ["Nothing here", "Здесь пусто"],
    "Нічого не знайшлося": ["Nothing found", "Ничего не нашлось"],
    "хв": ["min", "мин"],
    "{n} с": ["{n} s", "{n} с"],

    "Плейлисти": ["Playlists", "Плейлисты"],
    "Улюблені пісні": ["Liked songs", "Любимые песни"],
    "Альбоми": ["Albums", "Альбомы"],
    "Виконавці": ["Artists", "Исполнители"],
    "Підписки": ["Subscriptions", "Подписки"],
    "Історія": ["History", "История"],
    "Створи або збережи плейлист у YouTube Music.": ["Create or save a playlist in YouTube Music.", "Создай или сохрани плейлист в YouTube Music."],
    "Збережи альбом у бібліотеку в YouTube Music.": ["Save an album to your library in YouTube Music.", "Сохрани альбом в библиотеку YouTube Music."],
    "Тут з'являться виконавці треків з твоєї бібліотеки.": ["Artists from your library will show up here.", "Здесь появятся исполнители треков из твоей библиотеки."],
    "Підпишись на виконавця в YouTube Music.": ["Subscribe to an artist in YouTube Music.", "Подпишись на исполнителя в YouTube Music."],
    "Усі треки звідси вперемішку": ["Shuffle all tracks from here", "Все треки отсюда вперемешку"],
    "Швидкий вибір": ["Quick picks", "Быстрый выбор"],
    "Нове від твоїх виконавців": ["New from your artists", "Новое от твоих исполнителей"],
    "Мікс дня": ["Daily mix", "Микс дня"],
    "Улюблене впереміш зі схожим": ["Favorites mixed with similar", "Любимое вперемешку с похожим"],
    "Відкриття": ["Discover", "Открытия"],
    "Нове, схоже на те, що ти слухаєш": ["New music like what you play", "Новое, похожее на то, что ты слушаешь"],
    "Давно не слухав": ["Long time no hear", "Давно не слушал"],
    "Колись крутив часто, а тепер забув": ["Once on repeat, now forgotten", "Раньше крутил часто, а теперь забыл"],
    "Твої мікси": ["Your mixes", "Твои миксы"],
    "Збираю «{title}»…": ["Building “{title}”…", "Собираю «{title}»…"],
    "Поки нічого не знайшлося – послухай ще трохи": ["Nothing yet – listen a bit more", "Пока ничего не нашлось – послушай ещё немного"],
    "Бо ти слухав «{title}»": ["Because you listened to “{title}”", "Потому что ты слушал «{title}»"],
    "Нові релізи": ["New releases", "Новые релизы"],
    "Для тебе": ["For you", "Для тебя"],
    "Головна": ["Home", "Главная"],
    "Інші рекомендації": ["Other recommendations", "Другие рекомендации"],
    "Оновити": ["Refresh", "Обновить"],
    "YouTube Music не повернув рекомендацій.": ["YouTube Music returned no recommendations.", "YouTube Music не вернул рекомендаций."],
    "Пошук": ["Search", "Поиск"],
    "Введи назву треку, виконавця чи альбому вгорі – або натисни Ctrl+K.": ["Type a song, artist or album above – or press Ctrl+K.", "Введи название трека, исполнителя или альбома вверху – или нажми Ctrl+K."],
    "Треки": ["Songs", "Треки"],
    "Спробуй інший запит.": ["Try another search.", "Попробуй другой запрос."],
    "Тут будуть твої плейлисти, улюблені пісні, альбоми, виконавці й історія з YouTube Music.": ["Your YouTube Music playlists, liked songs, albums, artists and history will be here.", "Здесь будут твои плейлисты, любимые песни, альбомы, исполнители и история из YouTube Music."],
    "Бібліотека": ["Library", "Библиотека"],
    "Лайкни трек – і він з'явиться тут.": ["Like a track and it will show up here.", "Лайкни трек – и он появится здесь."],
    "Історія порожня": ["History is empty", "История пуста"],
    "Тут з'являться треки, які ти слухав у YouTube Music.": ["Tracks you played on YouTube Music will show up here.", "Здесь появятся треки, которые ты слушал в YouTube Music."],
    "Автоплейлист": ["Auto playlist", "Автоплейлист"],
    "Альбоми й сингли": ["Albums & singles", "Альбомы и синглы"],
    "YouTube Music не повернув нових релізів.": ["YouTube Music returned no new releases.", "YouTube Music не вернул новых релизов."],
    "Наступним": ["Play next", "Следующим"],
    "В чергу": ["Add to queue", "В очередь"],
    "У плейлист": ["Add to playlist", "В плейлист"],
    "Схожі треки": ["Similar tracks", "Похожие треки"],
    "Альбом": ["Album", "Альбом"],
    "Плейлист": ["Playlist", "Плейлист"],
    "Виконавець": ["Artist", "Исполнитель"],
    "Можливо, цей список видно лише після входу в акаунт.": ["This list may only be visible after signing in.", "Возможно, этот список виден только после входа в аккаунт."],
    "Тут з'являться треки, які ти слухав у Nota.": ["Tracks you play in Nota will show up here.", "Здесь появятся треки, которые ты слушал в Nota."],
    "Увійди в Google, щоб слухати зі своїм Premium і бачити бібліотеку.": ["Sign in with Google to use your Premium and see your library.", "Войди в Google, чтобы слушать со своим Premium и видеть библиотеку."],
    "Прибрати з історії": ["Remove from history", "Убрать из истории"],
    "Очистити історію пошуку": ["Clear search history", "Очистить историю поиска"],
    "Локальні файли": ["Local files", "Локальные файлы"],
    "Пошук у локальних файлах": ["Search local files", "Поиск в локальных файлах"],
    "Додати теку": ["Add folder", "Добавить папку"],
    "Прибрати теку": ["Remove folder", "Убрать папку"],
    "Пересканувати": ["Rescan", "Пересканировать"],
    "теки зараз немає": ["folder is not available", "папка сейчас недоступна"],
    "Шукаю файли…": ["Looking for files…", "Ищу файлы…"],
    "Сканую: {done} з {found}": ["Scanning: {done} of {found}", "Сканирую: {done} из {found}"],
    "не вдалося прочитати: {failed}": ["could not read: {failed}", "не удалось прочитать: {failed}"],
    "Додай теку з музикою – Nota знайде в ній mp3, m4a, flac, ogg, opus і wav.": ["Add a music folder – Nota will find mp3, m4a, flac, ogg, opus and wav files in it.", "Добавь папку с музыкой – Nota найдёт в ней mp3, m4a, flac, ogg, opus и wav."],
    "Файл не знайдено або він пошкоджений": ["The file is missing or damaged", "Файл не найден или повреждён"],

    "7 днів": ["7 days", "7 дней"],
    "30 днів": ["30 days", "30 дней"],
    "Рік": ["Year", "Год"],
    "Весь час": ["All time", "Всё время"],
    "Цей місяць": ["This month", "Этот месяц"],
    "Цей рік": ["This year", "Этот год"],
    "{y} рік": ["{y}", "{y} год"],
    "МІЙ ПІДСУМОК У NOTA": ["MY NOTA RECAP", "МОИ ИТОГИ В NOTA"],
    "ГОЛОВНИЙ ВИКОНАВЕЦЬ": ["TOP ARTIST", "ГЛАВНЫЙ ИСПОЛНИТЕЛЬ"],
    "ТОП-5 ТРЕКІВ": ["TOP 5 TRACKS", "ТОП-5 ТРЕКОВ"],
    "ХТО Я ЯК СЛУХАЧ": ["MY LISTENER TYPE", "КАКОЙ Я СЛУШАТЕЛЬ"],
    "Картинку збережено в «Зображення\\Nota» і скопійовано": ["Image saved to Pictures\\Nota and copied", "Картинка сохранена в «Изображения\\Nota» и скопирована"],
    "Картинку збережено в «Зображення\\Nota»": ["Image saved to Pictures\\Nota", "Картинка сохранена в «Изображения\\Nota»"],
    "Не вдалося зробити картинку: {error}": ["Couldn't create the image: {error}", "Не удалось сделать картинку: {error}"],
    "Найбільше музики – о {hour}:00.": ["You listen most at {hour}:00.", "Больше всего музыки – в {hour}:00."],
    "Ранкова пташка": ["Early bird", "Ранняя пташка"],
    "День починається з музики.": ["Your day starts with music.", "День начинается с музыки."],
    "Денний слухач": ["Daytime listener", "Дневной слушатель"],
    "Музика – фон для справ і дороги.": ["Music is the soundtrack to work and commutes.", "Музыка – фон для дел и дороги."],
    "Вечірній слухач": ["Evening listener", "Вечерний слушатель"],
    "Музика – щоб видихнути після дня.": ["Music to unwind after the day.", "Музыка – чтобы выдохнуть после дня."],
    "Нічна сова": ["Night owl", "Ночная сова"],
    "Найкраща музика – коли всі сплять.": ["The best music plays when everyone's asleep.", "Лучшая музыка – когда все спят."],
    "Найбільше – о {hour}:00": ["Peak at {hour}:00", "Больше всего – в {hour}:00"],
    "{hour}:00 – {minutes} хв": ["{hour}:00 – {minutes} min", "{hour}:00 – {minutes} мин"],
    "Статистика": ["Stats", "Статистика"],
    "Підсумок місяця": ["Month recap", "Итоги месяца"],
    "Підсумок року": ["Year recap", "Итоги года"],
    "Ще нічого не пораховано": ["Nothing counted yet", "Ещё ничего не посчитано"],
    "Трек зараховується, коли пограв 30 секунд або половину. Статистика зберігається лише на цьому ПК.": ["A play counts after 30 seconds or half the track. Stats are stored only on this PC.", "Трек засчитывается, если отыграл 30 секунд или половину. Статистика хранится только на этом ПК."],
    "Топ виконавців": ["Top artists", "Топ исполнителей"],
    "Топ треків": ["Top tracks", "Топ треков"],
    "Коли ти слухаєш": ["When you listen", "Когда ты слушаешь"],
    "Рахуємо з {date}. Статистика зберігається лише на цьому ПК.": ["Counting since {date}. Stats are stored only on this PC.", "Считаем с {date}. Статистика хранится только на этом ПК."],
    "У цьому періоді ще нічого не слухали. Трек зараховується після 30 секунд або половини.": ["Nothing played in this period yet. A play counts after 30 seconds or half the track.", "В этом периоде ещё ничего не слушали. Трек засчитывается после 30 секунд или половины."],
    "стільки ж, як минулим місяцем": ["same as last month", "столько же, сколько в прошлом месяце"],
    "стільки ж, як минулим роком": ["same as last year", "столько же, сколько в прошлом году"],
    "{change} % порівняно з минулим місяцем": ["{change}% vs last month", "{change} % по сравнению с прошлым месяцем"],
    "{change} % порівняно з минулим роком": ["{change}% vs last year", "{change} % по сравнению с прошлым годом"],
    "Твій підсумок": ["Your recap", "Твои итоги"],
    "Твій виконавець": ["Your artist", "Твой исполнитель"],
    "Твій топ-5": ["Your top 5", "Твой топ-5"],
    "Слухати топ періоду": ["Play top tracks", "Слушать топ периода"],
    "Картинка для сторіз": ["Story image", "Картинка для сторис"],
    "хвилин {day} – найактивніший день": ["minutes on {day} – your busiest day", "минут {day} – самый активный день"],
    "Факти": ["Facts", "Факты"],
    "Хто ти як слухач": ["Your listener type", "Какой ты слушатель"],

    "Нічого не грає": ["Nothing playing", "Ничего не играет"],
    "Реклама YouTube": ["YouTube ad", "Реклама YouTube"],
    "Обери трек": ["Pick a track", "Выбери трек"],
    "Повтор вимкнено": ["Repeat off", "Повтор выключен"],
    "Повтор черги": ["Repeat all", "Повтор очереди"],
    "Повтор треку": ["Repeat one", "Повтор трека"],
    "Повтор": ["Repeat", "Повтор"],
    "Перетягни, щоб змінити порядок": ["Drag to reorder", "Перетащи, чтобы изменить порядок"],
    "Прибрати з черги": ["Remove from queue", "Убрать из очереди"],
    "Черга порожня": ["Queue is empty", "Очередь пуста"],
    "Черга Nota – {date}": ["Nota queue – {date}", "Очередь Nota – {date}"],
    "Збережено плейлист «{title}» ({count})": ["Saved playlist “{title}” ({count})", "Сохранён плейлист «{title}» ({count})"],
    "Черга порожня. Увімкни трек або додай його кнопкою в списку.": ["The queue is empty. Play a track or add one with the button in a list.", "Очередь пуста. Включи трек или добавь его кнопкой в списке."],
    "{n} прослуховувань": ["{n} plays", "{n} прослушиваний"],
    "{n} вподобань": ["{n} likes", "{n} лайков"],
    "– реліз": ["– release", "– релиз"],
    "– опубліковано": ["– published", "– опубликовано"],
    "Завантажую статистику…": ["Loading stats…", "Загрузка статистики…"],
    "Увімкни трек – і тут з'явиться текст": ["Play a track and its lyrics will show up here", "Включи трек – и здесь появится текст"],
    "Шукаю текст…": ["Looking for lyrics…", "Ищу текст…"],
    "Тексту для цього треку не знайшлося": ["No lyrics found for this track", "Текст для этого трека не найден"],
    "Інструментал – без слів": ["Instrumental – no lyrics", "Инструментал – без слов"],
    "Не вдалося завантажити текст": ["Couldn't load lyrics", "Не удалось загрузить текст"],
    "Пісня вже твоєю мовою": ["The song is already in your language", "Песня уже на твоём языке"],
    "Для цього треку є лише текст без синхронізації.": ["Only unsynced lyrics are available for this track.", "Для этого трека есть только текст без синхронизации."],
    "Джерело тексту: {source}": ["Lyrics source: {source}", "Источник текста: {source}"],
    "Вийти з повного екрана (F11)": ["Exit full screen (F11)", "Выйти из полноэкранного режима (F11)"],
    "Текст на весь екран (F11)": ["Full-screen lyrics (F11)", "Текст на весь экран (F11)"],

    "Наведи камеру телефона на код. Телефон має бути в тій самій Wi-Fi мережі, що й ПК.": ["Point your phone's camera at the code. The phone must be on the same Wi-Fi network as the PC.", "Наведи камеру телефона на код. Телефон должен быть в той же Wi-Fi сети, что и ПК."],
    "Пульт вимкнено (remote_port = 0 у config.json) або ПК не в мережі.": ["The remote is off (remote_port = 0 in config.json) or the PC is offline.", "Пульт выключен (remote_port = 0 в config.json) или ПК не в сети."],
    "«{name}» хоче грати й керувати музикою Nota на цьому ПК і взяти вхід у Google для відтворення на телефоні. Дозволяй лише своєму телефону.": ["“{name}” wants to play and control music in Nota on this PC and use your Google sign-in for playback on the phone. Only allow your own phone.", "«{name}» хочет играть и управлять музыкой Nota на этом ПК и получить вход в Google для воспроизведения на телефоне. Разрешай только своему телефону."],
    "На паузі": ["Paused", "На паузе"],
    "Одразу грати": ["Play right away", "Сразу играть"],
    "Ні": ["No", "Нет"],
    "Діятиме з наступного запуску": ["Takes effect on next launch", "Вступит в силу при следующем запуске"],
    "Вечірку завершено": ["Party ended", "Вечеринка завершена"],
    "Гість додав: {title}": ["Guest added: {title}", "Гость добавил: {title}"],
    "Вимкнено": ["Off", "Выкл."],
    "Більше басів": ["More bass", "Больше басов"],
    "Голос": ["Vocals", "Голос"],
    "Свій": ["Custom", "Свой"],
    "Рок": ["Rock", "Рок"],
    "Електроніка": ["Electronic", "Электроника"],
    "Хіп-хоп": ["Hip-hop", "Хип-хоп"],
    "Поп": ["Pop", "Поп"],
    "Більше верхів": ["More treble", "Больше верхов"],
    "Ніч": ["Night", "Ночь"],
    "Назва пресету": ["Preset name", "Название пресета"],
    "Видалити пресет": ["Delete preset", "Удалить пресет"],
    "Звуковий ефект": ["Sound effect", "Звуковой эффект"],
    "Накладається поверх еквалайзера": ["Applied on top of the equalizer", "Накладывается поверх эквалайзера"],
    "Без ефекту": ["None", "Без эффекта"],
    "Під водою": ["Underwater", "Под водой"],
    "Концертна зала": ["Concert hall", "Концертный зал"],
    "Навколо голови": ["Around your head", "Вокруг головы"],
    "Старе радіо": ["Old radio", "Старое радио"],
    "Де закрив": ["Last used", "Где закрыл"],
    "{label} (основний)": ["{label} (primary)", "{label} (основной)"],
    "Як у системі": ["System default", "Как в системе"],
    "Nota запускатиметься разом з Windows": ["Nota will start with Windows", "Nota будет запускаться вместе с Windows"],
    "Автозапуск вимкнено": ["Autostart off", "Автозапуск выключен"],
    "Приватний режим увімкнено – Discord і Last.fm не бачать, що грає": ["Private mode on – Discord and Last.fm can't see what's playing", "Приватный режим включён – Discord и Last.fm не видят, что играет"],
    "Приватний режим": ["Private mode", "Приватный режим"],
    "Приватний режим: Discord і Last.fm не бачать, що ти слухаєш": ["Private mode: Discord and Last.fm can't see what you're listening to", "Приватный режим: Discord и Last.fm не видят, что ты слушаешь"],
    "Приватний режим вимкнено": ["Private mode off", "Приватный режим выключен"],
    "Підключено: {user} – скробли й «Зараз слухає»": ["Connected: {user} – scrobbles and “Now playing”", "Подключено: {user} – скробблы и «Сейчас слушает»"],
    "Скроблінг і «Зараз слухає»": ["Scrobbling and “Now playing”", "Скробблинг и «Сейчас слушает»"],
    "Відключити": ["Disconnect", "Отключить"],
    "Підключити": ["Connect", "Подключить"],
    "У браузері відкрилась сторінка Last.fm – натисни «Allow access»…": ["The Last.fm page opened in your browser – click “Allow access”…", "В браузере открылась страница Last.fm – нажми «Allow access»…"],
    "Last.fm підключено": ["Last.fm connected", "Last.fm подключён"],
    "Гучність вирівнюється": ["Volume normalization on", "Выравнивание громкости включено"],
    "Гучність треків нормалізується": ["Track loudness normalization on", "Нормализация громкости треков включена"],
    "Нормалізацію гучності вимкнено": ["Track loudness normalization off", "Нормализация громкости треков выключена"],
    "Однакова гучність треків": ["Consistent track loudness", "Одинаковая громкость треков"],
    "Різні треки грають на однаковому рівні за даними YouTube": ["Different tracks play at the same level using YouTube data", "Разные треки играют на одном уровне по данным YouTube"],
    "Вирівнювання гучності вимкнено": ["Volume normalization off", "Выравнивание громкости выключено"],

    "На головну": ["Go home", "На главную"],
    "Швидкі переходи": ["Quick links", "Быстрые переходы"],
    "Історія прослуховувань": ["Listening history", "История прослушиваний"],
    "Радіо від цього треку": ["Start radio", "Радио по этому треку"],
    "Нещодавно слухали": ["Recently played", "Недавно слушали"],
    "Назад": ["Back", "Назад"],
    "Вперед": ["Forward", "Вперёд"],
    "Відтворити": ["Play", "Воспроизвести"],
    "Пауза": ["Pause", "Пауза"],
    "Командна палітра": ["Command palette", "Командная палитра"],
    "Команда або пошук треку": ["Command or track search", "Команда или поиск трека"],
    "Команда або пошук треку…": ["Command or track search…", "Команда или поиск трека…"],
    "Згорнути": ["Minimize", "Свернуть"],
    "Розгорнути": ["Maximize", "Развернуть"],
    "Відновити": ["Restore", "Восстановить"],
    "Закрити": ["Close", "Закрыть"],
    "Треки, виконавці, альбоми": ["Songs, artists, albums", "Треки, исполнители, альбомы"],
    "Режим вечірки": ["Party mode", "Режим вечеринки"],
    "Пульт з телефона": ["Phone remote", "Пульт с телефона"],
    "Налаштування": ["Settings", "Настройки"],
    "Черга": ["Queue", "Очередь"],
    "Зберегти чергу як приватний плейлист у YouTube Music": ["Save the queue as a private YouTube Music playlist", "Сохранить очередь как приватный плейлист в YouTube Music"],
    "Зберегти": ["Save", "Сохранить"],
    "Очистити": ["Clear", "Очистить"],
    "Зараз грає": ["Now playing", "Сейчас играет"],
    "Попередній": ["Previous", "Предыдущий"],
    "Пауза / відтворення": ["Play / pause", "Пауза / воспроизведение"],
    "Пауза або відтворення": ["Play or pause", "Пауза или воспроизведение"],
    "Наступний": ["Next", "Следующий"],
    "Позиція треку": ["Track position", "Позиция трека"],
    "Текст": ["Lyrics", "Текст"],
    "Текст пісні": ["Lyrics", "Текст песни"],
    "Міні-плеєр": ["Mini player", "Мини-плеер"],
    "Гучність": ["Volume", "Громкость"],
    "Закрити": ["Close", "Закрыть"],
    "На весь екран (F11)": ["Full screen (F11)", "На весь экран (F11)"],
    "На весь екран": ["Full screen", "На весь экран"],
    "Переклад тексту": ["Translate lyrics", "Перевод текста"],
    "Зсув тексту для цього треку": ["Lyrics offset for this track", "Сдвиг текста для этого трека"],
    "Текст раніше на 0.5 с": ["Lyrics 0.5 s earlier", "Текст раньше на 0.5 с"],
    "Текст раніше на 0.5 секунди": ["Lyrics half a second earlier", "Текст раньше на полсекунды"],
    "Скинути зсув": ["Reset offset", "Сбросить сдвиг"],
    "Текст пізніше на 0.5 с": ["Lyrics 0.5 s later", "Текст позже на 0.5 с"],
    "Текст пізніше на 0.5 секунди": ["Lyrics half a second later", "Текст позже на полсекунды"],
    "Зберегти як плейлист": ["Save as playlist", "Сохранить как плейлист"],
    "Підключити телефон?": ["Connect phone?", "Подключить телефон?"],
    "Дозволяй, лише якщо на телефоні той самий код:": ["Allow only if the phone shows the same code:", "Разрешай, только если на телефоне тот же код:"],
    "Спарені пристрої": ["Paired devices", "Сопряжённые устройства"],
    "Відключити всі": ["Disconnect all", "Отключить все"],
    "Спарений раніше": ["Paired earlier", "Сопряжён ранее"],
    "Спарено {date}": ["Paired on {date}", "Сопряжено {date}"],
    "Адреса ПК у мережі – вибери ту, що в одній мережі з телефоном": ["PC address on the network – pick the one on the same network as your phone", "Адрес ПК в сети – выбери тот, что в одной сети с телефоном"],
    "Дозволити": ["Allow", "Разрешить"],
    "QR-код для підключення телефона": ["QR code to connect your phone", "QR-код для подключения телефона"],
    "Готово": ["Done", "Готово"],
    "Гості наводять камеру на код і з браузера додають пісні в кінець черги – без Nota й без доступу до керування. Телефони мають бути в тій самій Wi-Fi мережі.": ["Guests scan the code and add songs to the end of the queue from their browser – no app needed and no access to the controls. Phones must be on the same Wi-Fi network.", "Гости наводят камеру на код и из браузера добавляют песни в конец очереди – без Nota и без доступа к управлению. Телефоны должны быть в той же Wi-Fi сети."],
    "QR-код для гостей": ["QR code for guests", "QR-код для гостей"],
    "Завершити вечірку": ["End party", "Завершить вечеринку"],
    "Скасувати": ["Cancel", "Отмена"],
    "Запускати разом з Windows": ["Start with Windows", "Запускать вместе с Windows"],
    "Nota стартує згорнутою в трей": ["Nota starts minimized to the tray", "Nota запускается свёрнутой в трей"],
    "Вирівнювати гучність": ["Normalize volume", "Выравнивать громкость"],
    "Тихі й гучні треки звучать на одному рівні": ["Quiet and loud tracks play at the same level", "Тихие и громкие треки звучат на одном уровне"],
    "Статус у Discord": ["Discord status", "Статус в Discord"],
    "Що грає – у профілі Discord. Приватний режим (кнопка вгорі) теж його ховає": ["Shows what's playing on your Discord profile. Private mode (button at the top) hides it too", "Что играет – в профиле Discord. Приватный режим (кнопка вверху) тоже его скрывает"],
    "Рядок тексту в Discord": ["Lyrics line in Discord", "Строка текста в Discord"],
    "Поточний рядок пісні в статусі Discord (до 5 оновлень за 20 с – так дозволяє Discord)": ["The current lyrics line in your Discord status (up to 5 updates per 20 s – Discord's limit)", "Текущая строка песни в статусе Discord (до 5 обновлений за 20 с – так разрешает Discord)"],
    "Еквалайзер": ["Equalizer", "Эквалайзер"],
    "Пресет звуку – діє одразу": ["Sound preset – applies instantly", "Пресет звука – действует сразу"],
    "Плавний перехід між треками": ["Crossfade", "Плавный переход между треками"],
    "Кінець треку стихає, наступний наростає – без різких стиків": ["One track fades out as the next fades in – no abrupt cuts", "Конец трека затихает, следующий нарастает – без резких стыков"],
    "Продовжувати з того ж місця": ["Resume where you left off", "Продолжать с того же места"],
    "Черга, трек і позиція після запуску Nota": ["Queue, track and position after Nota starts", "Очередь, трек и позиция после запуска Nota"],
    "Відкривати на моніторі": ["Open on monitor", "Открывать на мониторе"],
    "«Де закрив» – там само, де Nota була востаннє; якщо монітора нема – на основному": ["“Last used” – where Nota was last time; if that monitor is gone – on the primary one", "«Где закрыл» – там же, где Nota была в последний раз; если монитора нет – на основном"],
    "Відкривати міні-плеєр на моніторі": ["Open mini player on monitor", "Открывать мини-плеер на мониторе"],
    "«Як Nota» – на тому ж моніторі, що й головне вікно; «Де закрив» – там, де міні-плеєр був востаннє": ["“Same as Nota” – on the monitor with the main window; “Last used” – where the mini player was last time", "«Как Nota» – на том же мониторе, что и главное окно; «Где закрыл» – там, где мини-плеер был в последний раз"],
    "Як Nota": ["Same as Nota", "Как Nota"],
    "Ховати головне вікно, коли відкрито міні-плеєр": ["Hide the main window while the mini player is open", "Скрывать главное окно, когда открыт мини-плеер"],
    "Після закриття міні-плеєра Nota повернеться": ["Nota comes back when you close the mini player", "После закрытия мини-плеера Nota вернётся"],
    "Жива обкладинка": ["Animated cover", "Живая обложка"],
    "На екрані «Зараз грає» обкладинка повільно рухається й ловить світло. Це анімація самої обкладинки, а не кліп артиста. Не діє, якщо у Windows вимкнено анімацію": [
      "On the Now playing screen the cover slowly moves and catches the light. This animates the cover itself, it is not a clip from the artist. Has no effect when animations are turned off in Windows",
      "На экране «Сейчас играет» обложка медленно движется и ловит свет. Это анимация самой обложки, а не клип артиста. Не действует, если в Windows отключена анимация",
    ],
    "Мова": ["Language", "Язык"],
    "Інтерфейс, трей і повідомлення": ["Interface, tray and messages", "Интерфейс, трей и сообщения"],

    "Nota – міні-плеєр": ["Nota – mini player", "Nota – мини-плеер"],
    "Відкрити Nota": ["Open Nota", "Открыть Nota"],
    "Сховати": ["Hide", "Скрыть"],
    "Сховати міні-плеєр": ["Hide mini player", "Скрыть мини-плеер"],
    "Увімкни трек у Nota": ["Play a track in Nota", "Включи трек в Nota"],
    "Попередній трек": ["Previous track", "Предыдущий трек"],
    "Наступний трек": ["Next track", "Следующий трек"],
    "Показати або сховати текст": ["Show or hide lyrics", "Показать или скрыть текст"],
    "Є лише текст без синхронізації – розгорни, щоб прочитати": ["Only unsynced lyrics – expand to read", "Есть только текст без синхронизации – разверни, чтобы прочитать"],
    "Гучність: {value}\u00a0%": ["Volume: {value}%", "Громкость: {value}\u00a0%"],
    "{value}\u00a0%": ["{value}%", "{value}\u00a0%"],
    "Немає доступу – відскануй QR-код ще раз": ["No access – scan the QR code again", "Нет доступа – отсканируй QR-код ещё раз"],
    "Помилка {status}": ["Error {status}", "Ошибка {status}"],
    "Вийшла Nota {version}": ["Nota {version} is out", "Вышла Nota {version}"],
    "Оновлення завантажиться, і Nota перезапуститься": ["The update will download and Nota will restart", "Обновление скачается, и Nota перезапустится"],
    "Оновити зараз": ["Update now", "Обновить сейчас"],
    "Пізніше": ["Later", "Позже"],
    "Що нового": ["What's new", "Что нового"],
    "Завантажую оновлення…": ["Downloading update…", "Скачиваю обновление…"],
    "Оновлення Nota": ["Nota updates", "Обновления Nota"],
    "Перевірити оновлення": ["Check for updates", "Проверить обновления"],
    "Перевіряю оновлення…": ["Checking for updates…", "Проверяю обновления…"],
    "Не вдалося перевірити оновлення: {error}": ["Couldn't check for updates: {error}", "Не удалось проверить обновления: {error}"],
    "Встановлено останню версію – {version}": ["You have the latest version – {version}", "Установлена последняя версия – {version}"],
    "Версія {version}": ["Version {version}", "Версия {version}"],
    "Слухати разом": ["Listen along", "Слушать вместе"],
    "Посилання скопійовано": ["Link copied", "Ссылка скопирована"],
    "Слухають разом: {n}": ["Listening along: {n}", "Слушают вместе: {n}"],
    "Слухаю разом з {name}": ["Listening along with {name}", "Слушаю вместе с {name}"],
    "Немає зв'язку з сервером – перепідключаюсь": ["No connection to the server – reconnecting", "Нет связи с сервером – переподключаюсь"],
    "Хост зник – чекаю…": ["The host is gone – waiting…", "Хост пропал – жду…"],
    "Трек недоступний: {title} – чекаю наступного": ["Track unavailable: {title} – waiting for the next one", "Трек недоступен: {title} – жду следующий"],
    "Друзі з Nota чутимуть те саме, що й ти, в ту саму секунду. Хто ще без Nota, за посиланням отримає сторінку завантаження.": [
      "Friends with Nota hear the same thing you do, at the same second. Anyone without Nota gets a download page from the link.",
      "Друзья с Nota услышат то же, что и ты, в ту же секунду. Кто ещё без Nota, по ссылке получит страницу загрузки.",
    ],
    "Створюю кімнату…": ["Creating a room…", "Создаю комнату…"],
    "Почати й скопіювати посилання": ["Start and copy the link", "Начать и скопировать ссылку"],
    "Посилання або код від друга": ["Link or code from a friend", "Ссылка или код от друга"],
    "Приєднатися": ["Join", "Присоединиться"],
    "Надішли посилання друзям. Поки ти ведеш, у статусі Discord є кнопка «Listen along».": [
      "Send the link to your friends. While you host, your Discord status has a “Listen along” button.",
      "Отправь ссылку друзьям. Пока ты ведёшь, в статусе Discord есть кнопка «Listen along».",
    ],
    "Скопіювати посилання": ["Copy link", "Скопировать ссылку"],
    "Завершити": ["End", "Завершить"],
    "Від'єднатися": ["Disconnect", "Отключиться"],
    "Приєднався слухач – разом: {n}": ["A listener joined – {n} listening along", "Присоединился слушатель – вместе: {n}"],
    "Відкривати кімнату самому": ["Open a room automatically", "Открывать комнату самому"],
    "Щойно заграє музика – у статусі Discord з'являється «Listen along». Після 10 хв тиші кімната закривається": [
      "As soon as music plays, your Discord status gets “Listen along”. After 10 minutes of silence the room closes",
      "Как только заиграет музыка – в статусе Discord появляется «Listen along». После 10 мин тишины комната закрывается",
    ],
    "Автокімнату призупинено – відкриється, коли знову почнеш слухати": [
      "Auto room paused – it opens when you start listening again",
      "Автокомната приостановлена – откроется, когда снова начнёшь слушать",
    ],
    "Відкрити зараз": ["Open now", "Открыть сейчас"],
  };

  const P = {
    "трек|треки|треків": [["track", "tracks"], ["трек", "трека", "треков"]],
    "хвилина музики|хвилини музики|хвилин музики": [["minute of music", "minutes of music"], ["минута музыки", "минуты музыки", "минут музыки"]],
    "прослуховування|прослуховування|прослуховувань": [["play", "plays"], ["прослушивание", "прослушивания", "прослушиваний"]],
    "різний трек|різні треки|різних треків": [["different track", "different tracks"], ["разный трек", "разных трека", "разных треков"]],
    "виконавець|виконавці|виконавців": [["artist", "artists"], ["исполнитель", "исполнителя", "исполнителей"]],
    "раз|рази|разів": [["time", "times"], ["раз", "раза", "раз"]],
    "вподобання|вподобання|вподобань": [["like", "likes"], ["лайк", "лайка", "лайков"]],
    "новий виконавець|нові виконавці|нових виконавців": [["new artist", "new artists"], ["новый исполнитель", "новых исполнителя", "новых исполнителей"]],
    "день поспіль з музикою|дні поспіль з музикою|днів поспіль з музикою": [["day in a row with music", "days in a row with music"], ["день подряд с музыкой", "дня подряд с музыкой", "дней подряд с музыкой"]],
  };
  const normalize = (code) => {
    const base = String(code || "").toLowerCase().split(/[-_]/)[0];
    return LANGS.includes(base) ? base : "en";
  };

  let lang = normalize(localStorage.getItem("nota.lang") || navigator.language);
  const listeners = [];

  const fill = (text, params) => (params ? text.replace(/\{(\w+)\}/g, (all, name) => (name in params ? String(params[name]) : all)) : text);

  function t(src, params) {
    const row = lang === "uk" ? null : D[src];
    return fill(row ? row[COLUMN[lang]] : src, params);
  }

  function plural(n, one, few, many) {
    const slavic = (forms) => {
      if (n >= 1000) return forms[2];
      const mod10 = n % 10;
      const mod100 = n % 100;
      if (mod10 === 1 && mod100 !== 11) return forms[0];
      if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) return forms[1];
      return forms[2];
    };
    if (lang === "uk") return slavic([one, few, many]);
    const row = P[`${one}|${few}|${many}`];
    if (!row) return slavic([one, few, many]);
    const forms = row[COLUMN[lang]];
    if (lang === "ru") return slavic(forms);
    return n === 1 ? forms[0] : forms[1];
  }

  const ATTRS = [
    ["i18nTitle", "title"],
    ["i18nAriaLabel", "aria-label"],
    ["i18nPlaceholder", "placeholder"],
    ["i18nAlt", "alt"],
  ];

  function applyI18n(root = document) {
    document.documentElement.lang = lang;
    for (const node of root.querySelectorAll("[data-i18n]")) {
      if (!node.dataset.i18n) node.dataset.i18n = node.textContent.trim();
      node.textContent = t(node.dataset.i18n);
    }
    for (const [key, attr] of ATTRS) {
      const selector = `[data-${key.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase())}]`;
      for (const node of root.querySelectorAll(selector)) {
        if (!node.dataset[key]) node.dataset[key] = node.getAttribute(attr) || "";
        node.setAttribute(attr, t(node.dataset[key]));
      }
    }
  }

  function setLanguage(code) {
    const next = normalize(code);
    localStorage.setItem("nota.lang", next);
    if (next === lang) return;
    lang = next;
    applyI18n();
    for (const listener of listeners) {
      try {
        listener(lang);
      } catch (error) {
        console.error(error);
      }
    }
  }

  window.t = t;
  window.plural = plural;
  window.applyI18n = applyI18n;
  window.i18n = {
    get lang() {
      return lang;
    },
    get locale() {
      return LOCALES[lang];
    },
    onChange: (listener) => listeners.push(listener),
  };

  applyI18n();

  const tauri = window.__TAURI__;
  if (tauri) {
    tauri.core
      .invoke("language_get")
      .then((info) => setLanguage(info.effective))
      .catch(() => {});
    tauri.event.listen("language", (event) => setLanguage(event.payload));
  }
})();
