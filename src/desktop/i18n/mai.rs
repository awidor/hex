//! The strings of MAI-Transcribe-2.5 on Azure, the second transcription
//! service: its rows in Settings › General › Transcription, the copy that
//! names Microsoft where it receives the audio, and the Get API key link
//! both services' key rows share.
//! Columns: Polish, Chinese (Simplified), Japanese, German, Spanish, Ukrainian.
//! French, Portuguese, Russian, Hungarian, and Turkish follow. All are
//! machine translations, none yet reviewed by a native speaker.

#[rustfmt::skip]
pub(super) const TRANSLATIONS: &[(&str, [&str; 6])] = &[
    ("Audio you dictate is sent to Microsoft for transcription", ["Nagrywany dźwięk jest wysyłany do Microsoft w celu transkrypcji", "你口述的音频会发送至 Microsoft 进行转写", "音声入力された音声は文字起こしのためMicrosoftに送信されます", "Deine diktierten Audioaufnahmen werden zur Transkription an Microsoft gesendet", "El audio que dictas se envía a Microsoft para su transcripción", "Аудіо, яке ви диктуєте, надсилається до Microsoft для транскрипції"]),
    ("Azure API key", ["Klucz API Azure", "Azure API 密钥", "Azure APIキー", "Azure-API-Schlüssel", "Clave de API de Azure", "Ключ API Azure"]),
    ("Azure endpoint", ["Punkt końcowy Azure", "Azure 终结点", "Azureエンドポイント", "Azure-Endpunkt", "Punto de conexión de Azure", "Кінцева точка Azure"]),
    ("Deployment name", ["Nazwa wdrożenia", "部署名称", "デプロイ名", "Name der Bereitstellung", "Nombre de la implementación", "Назва розгортання"]),
    ("Get API key", ["Uzyskaj klucz API", "获取 API 密钥", "APIキーを取得", "API-Schlüssel holen", "Obtener clave de API", "Отримати ключ API"]),
    ("Hex can't dictate until an Azure API key and endpoint are set", ["Hex nie może dyktować, dopóki nie ustawisz klucza API i punktu końcowego Azure", "设置 Azure API 密钥和终结点后，Hex 才能进行听写", "AzureのAPIキーとエンドポイントが設定されるまでHexで音声入力できません", "Hex kann nicht diktieren, bis ein Azure-API-Schlüssel und ein Endpunkt festgelegt sind", "Hex no puede dictar hasta que se configuren una clave de API y un punto de conexión de Azure", "Hex не може диктувати, доки не встановлено ключ API та кінцеву точку Azure"]),
    ("Live deployment", ["Wdrożenie na żywo", "实时部署", "ライブ用デプロイ", "Live-Bereitstellung", "Implementación en directo", "Розгортання для потокового режиму"]),
    ("Live text uses the {} deployment", ["Tekst na żywo używa wdrożenia {}", "实时文字使用 {} 部署", "ライブテキストはデプロイ {} を使用します", "Live-Text verwendet die Bereitstellung {}", "El texto en vivo usa la implementación {}", "Текст наживо використовує розгортання {}"]),
    ("Name or endpoint", ["Nazwa lub punkt końcowy", "名称或终结点", "名前またはエンドポイント", "Name oder Endpunkt", "Nombre o punto de conexión", "Назва або кінцева точка"]),
    ("Sends these terms to Microsoft with each dictation so it favors them", ["Wysyła te terminy do Microsoft przy każdym dyktowaniu, aby je preferować", "每次听写时将这些词条发送至 Microsoft，使其优先识别", "音声入力ごとにこれらの用語をMicrosoftに送信し、優先的に認識させます", "Sendet diese Begriffe bei jedem Diktat an Microsoft, damit sie bevorzugt werden", "Envía estos términos a Microsoft con cada dictado para que los favorezca", "Надсилає ці терміни до Microsoft з кожною диктовкою, щоб вона надавала їм перевагу"]),
    ("The Azure resource MAI-Transcribe runs on", ["Zasób Azure, na którym działa MAI-Transcribe", "运行 MAI-Transcribe 的 Azure 资源", "MAI-Transcribeが動作するAzureリソース", "Die Azure-Ressource, auf der MAI-Transcribe läuft", "El recurso de Azure en el que se ejecuta MAI-Transcribe", "Ресурс Azure, на якому працює MAI-Transcribe"]),
    ("Transcription uses {read} of {total} terms; the rest are too long to send", ["Transkrypcja używa {read} z {total} terminów; pozostałe są za długie, by je wysłać", "转写使用 {total} 个词条中的 {read} 个；其余词条太长，无法发送", "文字起こしは{total}件中{read}件の用語を使用します。残りは長すぎて送信できません", "Die Transkription verwendet {read} von {total} Begriffen; der Rest ist zu lang zum Senden", "La transcripción usa {read} de {total} términos; el resto son demasiado largos para enviarlos", "Транскрипція використовує {read} із {total} термінів; решта задовгі, щоб їх надіслати"]),
    ("Which service transcribes what you dictate", ["Która usługa transkrybuje to, co dyktujesz", "由哪个服务转写你的口述内容", "音声入力を文字起こしするサービス", "Welcher Dienst transkribiert, was du diktierst", "Qué servicio transcribe lo que dictas", "Який сервіс транскрибує те, що ви диктуєте"]),
    ("While Final text is Batch, each dictation is sent to Microsoft twice, roughly doubling your usage", ["Gdy Tekst końcowy to Po nagraniu, każde dyktowanie jest wysyłane do Microsoft dwa razy, mniej więcej podwajając zużycie", "当“最终文本”设为“完整转写”时，每次听写会发送至 Microsoft 两次，用量大约翻倍", "最終テキストが「一括」の間、音声入力は1回ごとに2回Microsoftに送信され、使用量がほぼ2倍になります", "Solange Endgültiger Text auf Batch eingestellt ist, wird jedes Diktat zweimal an Microsoft gesendet, was deine Nutzung ungefähr verdoppelt", "Mientras Texto final esté en Al soltar, cada dictado se envía a Microsoft dos veces, duplicando aproximadamente tu consumo", "Поки фінальний текст пакетний, кожна диктовка надсилається до Microsoft двічі, що приблизно подвоює використання"]),
    ("{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once", ["{} jest włączone w Labs, więc każde dyktowanie jest wysyłane do Microsoft dwa razy, mniej więcej podwajając zużycie. Na żywo wysyła je raz", "Labs 中的 {} 已开启，因此每次听写会发送至 Microsoft 两次，用量大约翻倍。“实时文本”只发送一次", "Labsで{}がオンになっているため、音声入力は1回ごとに2回Microsoftに送信され、使用量がほぼ2倍になります。「ライブ」なら1回のみです", "{} ist in Labs aktiviert, daher wird jedes Diktat zweimal an Microsoft gesendet, was deine Nutzung ungefähr verdoppelt. Live sendet es nur einmal", "{} está activado en Labs, así que cada dictado se envía a Microsoft dos veces, duplicando aproximadamente tu consumo. En directo lo envía una vez", "{} увімкнено в Labs, тому кожна диктовка надсилається до Microsoft двічі, що приблизно подвоює використання. Вживу надсилає її один раз"]),
];

#[rustfmt::skip]
pub(super) const FRENCH: &[(&str, &str)] = &[
    ("Audio you dictate is sent to Microsoft for transcription", "L'audio que vous dictez est envoyé à Microsoft pour être transcrit"),
    ("Azure API key", "Clé API Azure"),
    ("Azure endpoint", "Point de terminaison Azure"),
    ("Deployment name", "Nom du déploiement"),
    ("Get API key", "Obtenir une clé API"),
    ("Hex can't dictate until an Azure API key and endpoint are set", "Hex ne peut pas dicter tant qu'aucune clé API ni aucun point de terminaison Azure ne sont définis"),
    ("Live deployment", "Déploiement en direct"),
    ("Live text uses the {} deployment", "Le texte en direct utilise le déploiement {}"),
    ("Name or endpoint", "Nom ou point de terminaison"),
    ("Sends these terms to Microsoft with each dictation so it favors them", "Envoie ces termes à Microsoft à chaque dictée pour qu'il les privilégie"),
    ("The Azure resource MAI-Transcribe runs on", "La ressource Azure sur laquelle s'exécute MAI-Transcribe"),
    ("Transcription uses {read} of {total} terms; the rest are too long to send", "La transcription utilise {read} des {total} termes ; les autres sont trop longs pour être envoyés"),
    ("Which service transcribes what you dictate", "Le service qui transcrit ce que vous dictez"),
    ("While Final text is Batch, each dictation is sent to Microsoft twice, roughly doubling your usage", "Tant que Texte final est sur Par lot, chaque dictée est envoyée deux fois à Microsoft, ce qui double à peu près votre consommation"),
    ("{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once", "{} est activé dans Labs, donc chaque dictée est envoyée deux fois à Microsoft, ce qui double à peu près votre consommation. En direct ne l'envoie qu'une fois"),
];

#[rustfmt::skip]
pub(super) const PORTUGUESE: &[(&str, &str)] = &[
    ("Audio you dictate is sent to Microsoft for transcription", "O áudio que você dita é enviado à Microsoft para transcrição"),
    ("Azure API key", "Chave de API do Azure"),
    ("Azure endpoint", "Endpoint do Azure"),
    ("Deployment name", "Nome da implantação"),
    ("Get API key", "Obter chave de API"),
    ("Hex can't dictate until an Azure API key and endpoint are set", "O Hex não pode ditar até que uma chave de API e um endpoint do Azure sejam definidos"),
    ("Live deployment", "Implantação ao vivo"),
    ("Live text uses the {} deployment", "O texto ao vivo usa a implantação {}"),
    ("Name or endpoint", "Nome ou endpoint"),
    ("Sends these terms to Microsoft with each dictation so it favors them", "Envia estes termos à Microsoft a cada ditado para que ela os favoreça"),
    ("The Azure resource MAI-Transcribe runs on", "O recurso do Azure em que o MAI-Transcribe é executado"),
    ("Transcription uses {read} of {total} terms; the rest are too long to send", "A transcrição usa {read} de {total} termos; os demais são longos demais para enviar"),
    ("Which service transcribes what you dictate", "Qual serviço transcreve o que você dita"),
    ("While Final text is Batch, each dictation is sent to Microsoft twice, roughly doubling your usage", "Enquanto Texto final estiver em Em lote, cada ditado é enviado à Microsoft duas vezes, o que praticamente dobra o seu uso"),
    ("{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once", "{} está ativado no Labs, então cada ditado é enviado à Microsoft duas vezes, o que praticamente dobra o seu uso. Ao vivo envia uma vez"),
];

#[rustfmt::skip]
pub(super) const RUSSIAN: &[(&str, &str)] = &[
    ("Audio you dictate is sent to Microsoft for transcription", "Надиктованное аудио отправляется в Microsoft для расшифровки"),
    ("Azure API key", "Ключ API Azure"),
    ("Azure endpoint", "Конечная точка Azure"),
    ("Deployment name", "Имя развертывания"),
    ("Get API key", "Получить ключ API"),
    ("Hex can't dictate until an Azure API key and endpoint are set", "Hex не может диктовать, пока не заданы ключ API и конечная точка Azure"),
    ("Live deployment", "Развертывание для потокового режима"),
    ("Live text uses the {} deployment", "Текст в реальном времени использует развертывание {}"),
    ("Name or endpoint", "Имя или конечная точка"),
    ("Sends these terms to Microsoft with each dictation so it favors them", "Отправляет эти термины в Microsoft с каждой диктовкой, чтобы он отдавал им предпочтение"),
    ("The Azure resource MAI-Transcribe runs on", "Ресурс Azure, на котором работает MAI-Transcribe"),
    ("Transcription uses {read} of {total} terms; the rest are too long to send", "Расшифровка использует {read} из {total} терминов; остальные слишком длинные для отправки"),
    ("Which service transcribes what you dictate", "Какой сервис расшифровывает то, что вы диктуете"),
    ("While Final text is Batch, each dictation is sent to Microsoft twice, roughly doubling your usage", "Пока «Итоговый текст» установлен в «Пакетно», каждая диктовка отправляется в Microsoft дважды, что примерно удваивает расход"),
    ("{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once", "В Labs включено «{}», поэтому каждая диктовка отправляется в Microsoft дважды, что примерно удваивает расход. «В реальном времени» отправляет её один раз"),
];

#[rustfmt::skip]
pub(super) const HUNGARIAN: &[(&str, &str)] = &[
    ("Audio you dictate is sent to Microsoft for transcription", "A diktált hang átírás céljából a Microsofthoz kerül"),
    ("Azure API key", "Azure API-kulcs"),
    ("Azure endpoint", "Azure-végpont"),
    ("Deployment name", "Üzembe helyezés neve"),
    ("Get API key", "API-kulcs beszerzése"),
    ("Hex can't dictate until an Azure API key and endpoint are set", "A Hex nem tud diktálni, amíg nincs beállítva Azure API-kulcs és végpont"),
    ("Live deployment", "Élő üzembe helyezés"),
    ("Live text uses the {} deployment", "Az élő szöveg a(z) {} üzembe helyezést használja"),
    ("Name or endpoint", "Név vagy végpont"),
    ("Sends these terms to Microsoft with each dictation so it favors them", "Minden diktálásnál elküldi ezeket a kifejezéseket a Microsoftnak, hogy előnyben részesítse őket"),
    ("The Azure resource MAI-Transcribe runs on", "Az Azure-erőforrás, amelyen a MAI-Transcribe fut"),
    ("Transcription uses {read} of {total} terms; the rest are too long to send", "Az átírás {total} kifejezésből {read} kifejezést használ; a többi túl hosszú az elküldéshez"),
    ("Which service transcribes what you dictate", "Melyik szolgáltatás írja át, amit diktál"),
    ("While Final text is Batch, each dictation is sent to Microsoft twice, roughly doubling your usage", "Amíg a Végső szöveg Kötegelt, minden diktálás kétszer kerül elküldésre a Microsofthoz, ami nagyjából megduplázza a használatot"),
    ("{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once", "A(z) {} be van kapcsolva a Labsban, ezért minden diktálás kétszer kerül elküldésre a Microsofthoz, ami nagyjából megduplázza a használatot. Az Élő csak egyszer küldi el"),
];

#[rustfmt::skip]
pub(super) const TURKISH: &[(&str, &str)] = &[
    ("Audio you dictate is sent to Microsoft for transcription", "Sesli yazdığınız sesler, yazıya dökülmek üzere Microsoft'a gönderilir"),
    ("Azure API key", "Azure API anahtarı"),
    ("Azure endpoint", "Azure uç noktası"),
    ("Deployment name", "Dağıtım adı"),
    ("Get API key", "API anahtarı al"),
    ("Hex can't dictate until an Azure API key and endpoint are set", "Bir Azure API anahtarı ve uç noktası ayarlanmadan Hex sesli yazamaz"),
    ("Live deployment", "Canlı dağıtım"),
    ("Live text uses the {} deployment", "Canlı metin {} dağıtımını kullanır"),
    ("Name or endpoint", "Ad veya uç nokta"),
    ("Sends these terms to Microsoft with each dictation so it favors them", "Bu terimleri her sesli yazmada Microsoft'a gönderir, böylece onları tercih eder"),
    ("The Azure resource MAI-Transcribe runs on", "MAI-Transcribe'ın çalıştığı Azure kaynağı"),
    ("Transcription uses {read} of {total} terms; the rest are too long to send", "Yazıya dökme {total} terimden {read} tanesini kullanır; geri kalanı gönderilemeyecek kadar uzun"),
    ("Which service transcribes what you dictate", "Sesli yazdıklarınızı hangi hizmetin yazıya döktüğü"),
    ("While Final text is Batch, each dictation is sent to Microsoft twice, roughly doubling your usage", "Son metin Toplu iken her sesli yazma Microsoft'a iki kez gönderilir ve kullanımınızı yaklaşık iki katına çıkarır"),
    ("{} is on in Labs, so each dictation is sent to Microsoft twice, roughly doubling your usage. Live sends it once", "{} Labs'ta açık, bu yüzden her sesli yazma Microsoft'a iki kez gönderilir ve kullanımınızı yaklaşık iki katına çıkarır. Canlı bir kez gönderir"),
];
