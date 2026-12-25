// The app catalog, one app a line: category|bundle id|Home Screen name|other names (comma
// separated). The order is stable: the Apple apps of `KnownApps.common`, Apple's other apps
// (ids from Apple's deployment guide, "Bundle IDs for native iPhone and iPad apps"), then
// third-party apps by category. Third-party ids were checked against the App Store's lookup
// API; `scripts/verify-known-apps.py` checks them again.
enum KnownAppData {
    static let table = """
    apple|com.apple.Preferences|Settings|
    apple|com.apple.mobilesafari|Safari|
    messaging|com.apple.MobileSMS|Messages|iMessage
    apple|com.apple.mobilenotes|Notes|
    apple|com.apple.mobilecal|Calendar|
    apple|com.apple.reminders|Reminders|
    apple|com.apple.mobileslideshow|Photos|
    apple|com.apple.mobilemail|Mail|
    apple|com.apple.Maps|Maps|Apple Maps
    apple|com.apple.mobiletimer|Clock|
    apple|com.apple.DocumentsApp|Files|
    apple|com.apple.MobileAddressBook|Contacts|
    apple|com.apple.mobilephone|Phone|
    apple|com.apple.Passbook|Wallet|Apple Wallet
    apple|com.apple.Passwords|Passwords|Apple Passwords
    apple|com.apple.AppStore|App Store|
    apple|com.apple.camera|Camera|
    apple|com.apple.weather|Weather|
    apple|com.apple.calculator|Calculator|
    messaging|com.apple.facetime|FaceTime|
    apple|com.apple.Music|Music|Apple Music
    apple|com.apple.tv|TV|Apple TV
    apple|com.apple.podcasts|Podcasts|Apple Podcasts
    apple|com.apple.iBooks|Books|Apple Books
    apple|com.apple.news|News|Apple News
    apple|com.apple.stocks|Stocks|
    apple|com.apple.Health|Health|
    apple|com.apple.Fitness|Fitness|
    apple|com.apple.Home|Home|
    apple|com.apple.findmy|Find My|
    apple|com.apple.shortcuts|Shortcuts|
    apple|com.apple.VoiceMemos|Voice Memos|
    apple|com.apple.Translate|Translate|
    apple|com.apple.measure|Measure|
    apple|com.apple.compass|Compass|
    apple|com.apple.Magnifier|Magnifier|
    apple|com.apple.freeform|Freeform|
    apple|com.apple.journal|Journal|
    apple|com.apple.Preview|Preview|
    apple|com.apple.games|Games|
    apple|com.apple.GenerativePlaygroundApp|Playground|Image Playground
    apple|com.apple.rsvp|Invites|
    apple|com.apple.tips|Tips|
    apple|com.apple.Bridge|Watch|Apple Watch
    apple|com.apple.MobileStore|iTunes Store|
    apple|com.apple.store.Jolly|Apple Store|
    apple|com.apple.music.classical|Classical|Apple Music Classical
    apple|com.apple.iCloudDriveApp|iCloud Drive|
    apple|com.apple.Pages|Pages|
    apple|com.apple.Numbers|Numbers|
    apple|com.apple.Keynote|Keynote|
    apple|com.apple.iMovie|iMovie|
    apple|com.apple.mobilegarageband|GarageBand|
    apple|com.apple.clips|Clips|
    apple|com.apple.TestFlight|TestFlight|
    apple|com.apple.sports|Sports|Apple Sports
    apple|com.apple.Playgrounds|Swift Playground|
    apple|com.apple.classroom|Classroom|
    apple|com.apple.Photo-Booth|Photo Booth|
    apple|com.apple.visionproapp|Apple Vision Pro|
    messaging|net.whatsapp.WhatsApp|WhatsApp|Whats App
    messaging|net.whatsapp.WhatsAppSMB|WhatsApp Business|WA Business
    messaging|ph.telegra.Telegraph|Telegram|
    messaging|org.whispersystems.signal|Signal|
    messaging|com.facebook.Messenger|Messenger|Facebook Messenger,FB Messenger
    messaging|com.hammerandchisel.discord|Discord|
    messaging|com.tinyspeck.chatlyio|Slack|
    messaging|com.microsoft.skype.teams|Teams|Microsoft Teams,MS Teams
    messaging|us.zoom.videomeetings|Zoom|Zoom Workplace
    messaging|com.google.Dynamite|Google Chat|
    messaging|com.google.Tachyon|Google Meet|Meet
    messaging|com.viber|Viber|
    messaging|jp.naver.line|LINE|
    messaging|com.tencent.xin|WeChat|Weixin
    messaging|com.iwilab.KakaoTalk|KakaoTalk|
    messaging|ch.threema.iapp|Threema|
    messaging|com.google.GVDialer|Google Voice|GV
    messaging|com.groupme.iphone-app|GroupMe|
    messaging|im.vector.app|Element Classic|Element
    messaging|com.wearezeta.zclient.ios|Wire|
    messaging|com.truesoftware.TrueCallerOther|Truecaller|
    messaging|co.happybits.marcopolo|Marco Polo|
    messaging|com.tinginteractive.usms|TextNow|
    social|com.burbn.instagram|Instagram|Insta,IG
    social|com.facebook.Facebook|Facebook|FB
    social|com.atebits.Tweetie2|X|Twitter
    social|com.burbn.barcelona|Threads|
    social|com.zhiliaoapp.musically|TikTok|Tik Tok
    social|com.toyopagroup.picaboo|Snapchat|Snap
    social|com.reddit.Reddit|Reddit|
    social|com.linkedin.LinkedIn|LinkedIn|
    social|pinterest|Pinterest|
    social|com.tumblr.tumblr|Tumblr|
    social|xyz.blueskyweb.app|Bluesky|Blue Sky
    social|org.joinmastodon.app|Mastodon|
    social|AlexisBarreyat.BeReal|BeReal|
    social|com.cardify.tinder|Tinder|
    social|com.moxco.bumble|Bumble|
    social|co.hinge.mobile.ios|Hinge|
    social|com.nextdoor.nextdoor|Nextdoor|
    social|com.quora.app.mobile|Quora|
    social|com.xing.XING|XING|
    social|in.mohalla.sharechat|ShareChat|
    social|co.yellw.Yellow|Yubo|
    social|com.bd.nproject|Lemon8|
    social|com.strava.stravaride|Strava|
    mail|com.google.Gmail|Gmail|Google Mail
    mail|com.microsoft.Office.Outlook|Outlook|Microsoft Outlook
    mail|com.yahoo.Aerogram|Yahoo Mail|
    mail|ch.protonmail.protonmail|Proton Mail|ProtonMail
    mail|com.readdle.smartemail|Spark|Spark Mail
    mail|com.unitedinternet.mmc.mobile.gmx.iosmailer|GMX Mail|GMX
    mail|de.web.mobilenavigator|WEB.DE Mail|web.de
    mail|com.aol.mobile.aolclient|AOL Mail|AOL
    mail|de.tutao.tutanota|Tuta Mail|Tutanota
    mail|com.superhuman.Superhuman|Superhuman|
    mail|de.telekom.telekommail|Telekom Mail|T-Online
    mail|it.italiaonline.liberomail|Libero Mail|
    browsers|com.google.chrome.ios|Chrome|Google Chrome
    browsers|org.mozilla.ios.Firefox|Firefox|
    browsers|com.microsoft.msedge|Edge|Microsoft Edge
    browsers|com.brave.ios.browser|Brave|
    browsers|com.opera.OperaTouch|Opera|
    browsers|com.duckduckgo.mobile.ios|DuckDuckGo|DDG
    browsers|company.thebrowser.ArcMobile2|Arc Search|
    browsers|com.ecosia.ecosiaapp|Ecosia|
    browsers|org.mozilla.ios.Focus|Firefox Focus|
    browsers|com.google.GoogleMobile|Google|Google Search
    browsers|com.openai.chat|ChatGPT|Chat GPT
    browsers|com.anthropic.claude|Claude|
    browsers|com.google.gemini|Gemini|Google Gemini
    browsers|ai.perplexity.app|Perplexity|
    music|com.spotify.client|Spotify|
    music|com.google.ios.youtubemusic|YouTube Music|YT Music
    music|com.amazon.mp3.AmazonCloudPlayer|Amazon Music|
    music|com.pandora|Pandora|
    music|com.soundcloud.TouchApp|SoundCloud|
    music|com.deezer.Deezer|Deezer|
    music|com.aspiro.TIDAL|TIDAL|
    music|com.clearchannel.iheartradio|iHeart|iHeartRadio
    music|com.shazam.Shazam|Shazam|
    music|com.tunein.TuneInRadio|TuneIn Radio|TuneIn
    music|com.siriusxm.siriusxmonline|SiriusXM|
    music|com.anghami.anghami|Anghami|
    music|com.Saavn.Saavn|JioSaavn|Saavn
    music|com.til.gaana|Gaana|
    music|com.Bharti.AirtelMusicApp|Wynk Music|Wynk
    music|com.audible.iphone|Audible|
    music|com.bbc.sounds|BBC Sounds|
    music|br.com.studiosol.AplicativoPalcoIPhone|Palco MP3|
    music|br.com.suamusica.Sua-Mu-sica|Sua Música|
    music|com.radiofrance.RadioFrance|Radio France|
    video|com.google.ios.youtube|YouTube|You Tube
    video|com.netflix.Netflix|Netflix|
    video|com.amazon.aiv.AIVApp|Prime Video|Amazon Prime Video
    video|com.disney.disneyplus|Disney+|Disney Plus
    video|com.hulu.plus|Hulu|
    video|com.wbd.stream|HBO Max|Max,HBO
    video|com.peacocktv.peacock|Peacock|
    video|com.cbsvideo.app|Paramount+|Paramount Plus
    video|tv.twitch|Twitch|
    video|com.vimeo|Vimeo|
    video|com.plexapp.plex|Plex|
    video|org.videolan.vlc-ios|VLC|
    video|com.crunchyroll.iphone|Crunchyroll|
    video|com.adrise.tubitv|Tubi|
    video|tv.pluto.ios|Pluto TV|
    video|com.google.ios.youtubeunplugged|YouTube TV|
    video|de.zdf.mediathek.universal|ZDF|
    video|de.swr.avp.ard.tablet|ARD Mediathek|ARD
    video|de.prosiebensat1digital.seventv|Joyn|
    video|com.rtlinteractive.tvnow|RTL+|RTL Plus,TV Now
    video|de.sky.skyonline|WOW|
    video|uk.co.bbc.iplayer|BBC iPlayer|iPlayer
    video|com.itv.itvplayer|ITVX|ITV
    video|uk.co.channel4.ios.4od|Channel 4|All 4
    video|com.bskyb.skygo|Sky Go|
    video|fr.francetv.apps.pluzz|france.tv|France TV
    video|com.tf1.applitf1|TF1+|MyTF1
    video|com.canalplusdistrib.mycanal.prod|CANAL+|Canal Plus
    video|es.rtve.HDiPad|RTVE Play|RTVE
    video|com.antena3.atresplayer|atresplayer|Atres Player
    video|it.rainet.ipad.raitv|RaiPlay|Rai Play
    video|it.mediaset.video.iphone|Mediaset Infinity|Infinity
    video|in.startv.hotstar|JioHotstar|Hotstar,Disney+ Hotstar
    video|com.zeeTV.DIDS4|ZEE5|Zee
    video|com.msmpl.sonyliviphone|Sony LIV|SonyLIV
    video|com.globo.hydra|Globoplay|Globo Play
    podcasts|au.com.shiftyjelly.podcasts|Pocket Casts|
    podcasts|fm.overcast.overcast|Overcast|
    podcasts|co.supertop.Castro-2|Castro|
    podcasts|com.jamawkinaw.downcast|Downcast|
    podcasts|com.podimo.podimoapp|Podimo|
    podcasts|fm.castbox.audiobook.radio.podcast|Castbox|
    podcasts|com.vlv.kukufm|Kuku FM|
    maps|com.google.Maps|Google Maps|GMaps
    maps|com.waze.iphone|Waze|
    maps|com.ubercab.UberClient|Uber|
    maps|com.zimride.instant|Lyft|
    maps|ee.mtakso.client|Bolt|
    maps|de.intelligentapps.ott.client|FREENOW|Free Now
    maps|olacabs.OlaCabs|Ola|Ola Cabs
    maps|bike.rapido.customer|Rapido|
    maps|com.99taxis|99|99 Taxi
    maps|com.cabify.iosrider|Cabify|
    maps|azdev.citymapper|Citymapper|
    maps|com.here.app.HERESuite|HERE WeGo|Here Maps
    maps|com.tranzmate.tranzmate1|Moovit|
    maps|com.deutschebahn.navigator|DB Navigator|Deutsche Bahn,DB
    maps|com.thetrainline.iphone|Trainline|
    maps|com.voyages-sncf.app|SNCF Connect|SNCF
    maps|com.renfeviajeros.ticket|Renfe|
    maps|com.promptu.ProntoTreno|Trenitalia|
    maps|com.accenture.ntvapp|Italo|
    maps|cris.org.in.prs.ima|IRCTC Rail Connect|IRCTC
    maps|com.limebike|Lime|
    maps|com.car2go.app|Free2move|
    food|com.ubercab.UberEats|Uber Eats|UberEats
    food|doordash.DoorDashConsumer|DoorDash|Door Dash
    food|com.grubhub.search|Grubhub|
    food|com.instacart|Instacart|
    food|com.deliveroo.orderapp|Deliveroo|
    food|com.justeat.JUSTEAT|Just Eat|
    food|com.yourdelivery.lieferando|Lieferando|
    food|com.woltapp.wolt|Wolt|
    food|com.glovo.glovo|Glovo|
    food|com.moonsted.TGTG|Too Good To Go|TooGoodToGo
    food|com.zomato.zomato|Zomato|
    food|bundl.swiggy|Swiggy|
    food|com.grofers.consumer|Blinkit|
    food|com.zeptonow.customer|Zepto|
    food|br.com.brainweb.ifood|iFood|
    food|com.grability.rappi|Rappi|
    food|com.mcdonalds.mobileapp|McDonald's|McDonalds
    food|com.starbucks.mystarbucks|Starbucks|
    food|com.contextoptional.OpenTable|OpenTable|
    food|com.c4mprod.lafourchette|TheFork|The Fork
    food|com.yelp.yelpiphone|Yelp|
    food|com.rewe.iosapp|REWE|
    shopping|com.amazon.Amazon|Amazon|Amazon Shopping
    shopping|com.ebay.iphone|eBay|
    shopping|com.walmart.electronics|Walmart|
    shopping|com.target.Target|Target|
    shopping|com.etsy.etsyforios|Etsy|
    shopping|com.contextlogic.Wish|Wish|
    shopping|com.einnovation.temu|Temu|
    shopping|zzkko.com.ZZKKO|SHEIN|
    shopping|com.alibaba.iAliexpress|AliExpress|
    shopping|com.bestbuy.buyphone|Best Buy|
    shopping|com.costco.costco|Costco|
    shopping|com.ebaykleinanzeigen.ebc|Kleinanzeigen|eBay Kleinanzeigen
    shopping|de.otto.shop|OTTO|
    shopping|de.zalando.iphone|Zalando|
    shopping|lt.manodrabuziai.fr|Vinted|
    shopping|fr.leboncoin.Leboncoin|leboncoin|Le Bon Coin
    shopping|com.subito.subito|Subito|
    shopping|com.tesco.grocery|Tesco|
    shopping|com.asos.asos|ASOS|
    shopping|com.appflipkart.flipkart|Flipkart|
    shopping|com.myntra.Myntra|Myntra|
    shopping|com.meesho.Meesho|Meesho|
    shopping|com.3mosquitos.MercadoLibre|Mercado Livre|Mercado Libre
    shopping|com.beeasy.shopee.br|Shopee|
    shopping|com.ingka.ikea.app|IKEA|
    shopping|com.hm.goe|H&M|H and M
    shopping|com.inditex.zara.iphone|Zara|
    shopping|com.lidl.eci.lidl.plus|Lidl Plus|Lidl
    shopping|de.dm.meindm|dm|dm-drogerie
    shopping|de.payback.client.iphone|PAYBACK|
    banking|com.yourcompany.PPClient|PayPal|Pay Pal
    banking|net.kortina.labs.Venmo|Venmo|
    banking|com.squareup.cash|Cash App|CashApp
    banking|com.chase|Chase|Chase Mobile
    banking|com.bankofamerica.BofA|Bank of America|BofA
    banking|com.wf.mobilebanking|Wells Fargo|
    banking|com.citigroup.citimobile|Citi Mobile|Citi,Citibank
    banking|com.capitalone.enterprisemobilebanking|Capital One|
    banking|com.americanexpress.amexservice|Amex|American Express
    banking|com.robinhood.release.Robinhood|Robinhood|
    banking|com.vilcsak.bitcoin2|Coinbase|
    banking|com.revolut.revolut|Revolut|
    banking|de.no26.Number26|N26|
    banking|com.transferwise.Transferwise|Wise|TransferWise
    banking|de.starfinanz.Finanzstatus|Sparkasse|
    banking|de.ingdiba.bankingapp|ING|ING Banking
    banking|de.dkb.banking|DKB|
    banking|com.db.pbc.ng.mobile|Deutsche Bank|
    banking|de.softgames.commerzbank|Commerzbank|
    banking|de.traderepublic.app|Trade Republic|
    banking|com.klarna.app|Klarna|
    banking|io.b2a.BankProd|Monzo|
    banking|uk.co.barclays.bmbappstore|Barclays|
    banking|uk.co.hsbc.hsbcukmobilebanking|HSBC UK|HSBC
    banking|com.lloydstsb.LloydsTSB|Lloyds|Lloyds Bank
    banking|com.bbva.BBVAMovil|BBVA|
    banking|com.isban.bancosantander.es.public|Santander|
    banking|com.thenetfirm.mobile.wapicon.WapIcon|CaixaBank|La Caixa,CaixaBankNow
    banking|com.intesasanpaolo.ibiphone|Intesa Sanpaolo|Intesa
    banking|com.internet.unicredit.iphoneapp|UniCredit|Mobile Banking UniCredit
    banking|com.google.paisa|Google Pay|GPay
    banking|com.phonepe.PhonePeApp|PhonePe|Phone Pe
    banking|com.one97.paytm|Paytm|
    banking|com.sbi.lotusintouch|YONO SBI|SBI,Yono
    banking|com.hdfcbank.ios.now|HDFC Bank|HDFC
    banking|com.icicibank.imobile|iMobile|ICICI
    banking|com.dreamplug.cred|CRED|
    banking|com.nu.iphone|Nubank|Nu
    banking|com.itau.iphone.varejo|Itaú|Itau
    banking|com.picpay.PicPay|PicPay|
    banking|br.com.intermedium|Inter|Banco Inter
    passwords|com.agilebits.onepassword-ios|1Password|One Password
    passwords|com.lastpass.ilastpass|LastPass|Last Pass
    passwords|com.8bit.bitwarden|Bitwarden|
    passwords|com.dashlane.dashlanephonefinal|Dashlane|
    passwords|me.proton.pass.ios|Proton Pass|
    passwords|D4D2433BGC|Keeper|Keeper Password Manager
    passwords|com.nordpass.ios.app.password.manager|NordPass|
    authenticators|com.google.Authenticator|Authenticator|Google Authenticator
    authenticators|com.microsoft.azureauthenticator|Microsoft Authenticator|MS Authenticator
    authenticators|com.authy|Authy|Twilio Authy
    authenticators|com.duosecurity.DuoMobile|Duo Mobile|Duo
    authenticators|com.twofas.org|2FAS Auth|2FAS
    authenticators|com.okta.mobile|Okta Verify|Okta
    travel|com.airbnb.app|Airbnb|
    travel|com.booking.BookingApp|Booking.com|Booking
    travel|com.expedia.booking|Expedia|
    travel|com.hotels.HotelsNearMe|Hotels.com|Hotels
    travel|com.tripadvisor.LocalPicks|Tripadvisor|Trip Advisor
    travel|net.skyscanner.iphone|Skyscanner|
    travel|com.kayak.travel|KAYAK|
    travel|com.united.UnitedCustomerFacingIPhone|United|United Airlines
    travel|com.delta.iphone.ver1|Fly Delta|Delta
    travel|com.aa.AmericanAirlines|American|American Airlines
    travel|com.southwest.iphoneprod|Southwest|
    travel|com.lufthansa.launcher|Lufthansa|
    travel|com.ryanair.cheapflights|Ryanair|
    travel|com.mttnow.iphone.easyjet|easyJet|
    travel|com.airfrance.mobile.iphone.afmobile|Air France|
    travel|com.Iphone.MMT|MakeMyTrip|Make My Trip
    travel|com.goibibo.Goibibo|Goibibo|
    travel|de.check24.check24|CHECK24|
    travel|com.flightyapp.flighty|Flighty|
    news|com.nytimes.NYTimes|NYTimes|New York Times,NYT
    news|com.pointabout.washingtonpost|Washington Post|WaPo
    news|com.cnn.iphone|CNN|
    news|uk.co.bbc.newsuk|BBC News|
    news|com.foxnews.foxnews|Fox News|
    news|com.dowjones.WSJ.ipad|WSJ|Wall Street Journal
    news|de.spiegel.spon|SPIEGEL|Der Spiegel
    news|de.bild.newsapp|BILD|
    news|de.tagesschau.Tagesschau|tagesschau|
    news|de.zeit.online|ZEIT ONLINE|Die Zeit
    news|fr.lemonde.LeMonde|Le Monde|
    news|com.2ergoTOI.jayant|Times of India|TOI
    news|com.flipboard.flipboard-ipad|Flipboard|
    news|com.espn.ScoreCenter|ESPN|
    productivity|com.google.Docs|Google Docs|Docs
    productivity|com.google.Sheets|Google Sheets|Sheets
    productivity|com.google.Slides|Google Slides|Slides
    productivity|com.google.calendar|Google Calendar|GCal
    productivity|com.google.tasks|Google Tasks|
    productivity|com.microsoft.Office.Word|Word|Microsoft Word
    productivity|com.microsoft.Office.Excel|Excel|Microsoft Excel
    productivity|com.microsoft.Office.Powerpoint|PowerPoint|Power Point
    productivity|com.microsoft.officemobile|Copilot|Microsoft Copilot,Microsoft 365,Office
    productivity|com.microsoft.to-do|To Do|Microsoft To Do
    productivity|com.todoist.ios|Todoist|
    productivity|com.culturedcode.ThingsiPhone|Things|Things 3
    productivity|com.TickTick.task|TickTick|Tick Tick
    productivity|com.asana.Asana|Asana|
    productivity|com.fogcreek.trello|Trello|
    productivity|com.atlassian.jira.app|Jira|
    productivity|com.monday.monday|monday.com|Monday
    productivity|notion.id|Notion|
    productivity|com.adobe.Adobe-Reader|Acrobat Reader|Adobe Reader,Acrobat
    productivity|com.github.stormbreaker.prod|GitHub|Git Hub
    productivity|com.duolingo.DuolingoMobile|Duolingo|
    productivity|com.linguee.DeepLMobileTranslator|DeepL|
    productivity|com.google.Translate|Google Translate|
    productivity|com.flexibits.fantastical2.iphone|Fantastical|
    productivity|com.docusign.DocuSignIt|Docusign|
    productivity|com.figma.FigmaMirror|Figma|
    productivity|com.canva.canvaeditor|Canva|
    notes|com.evernote.iPhone.Evernote|Evernote|
    notes|com.google.Keep|Google Keep|Keep
    notes|com.microsoft.onenote|OneNote|One Note
    notes|md.obsidian|Obsidian|
    notes|net.shinyfrog.bear-iOS|Bear|
    notes|com.gingerlabs.Notability|Notability|
    notes|com.goodnotesapp.x|Goodnotes|
    notes|com.lukilabs.lukiapp|Craft|
    notes|com.zoho.notebook|Notebook|Zoho Notebook
    cloud|com.google.Drive|Google Drive|Drive
    cloud|com.getdropbox.Dropbox|Dropbox|
    cloud|com.microsoft.skydrive|OneDrive|One Drive
    cloud|net.box.BoxNet|Box|
    cloud|mega.ios|MEGA|
    cloud|ch.protonmail.drive|Proton Drive|
    cloud|com.pcloud.pcloud|pCloud|
    cloud|com.wetransfer.app|WeTransfer|
    cloud|de.telekom.Mediencenter|MagentaCLOUD|Magenta Cloud
    cloud|com.nextcloud.Talk|Nextcloud Talk|
    cloud|it.twsweb.Nextcloud|Nextcloud|
    photo|com.google.photos|Google Photos|
    photo|com.adobe.lrmobilephone|Lightroom|Adobe Lightroom
    photo|com.adobe.PSMobile|Photoshop Express|PS Express
    photo|com.niksoftware.snapseedforipad|Snapseed|
    photo|com.lemon.lvoverseas|CapCut|Cap Cut
    photo|com.picsart.studio|Picsart|
    health|com.myfitnesspal.mfp|MyFitnessPal|My Fitness Pal
    health|com.fitbit.FitbitMobile|Google Health|Fitbit
    health|com.garmin.connect.mobile|Garmin Connect|Garmin
    health|com.ouraring.oura|Oura|
    health|com.whoop.iphone|WHOOP|
    health|com.nike.nikeplus-gps|Nike Run Club|NRC
    health|com.calm.calmapp|Calm|
    health|com.getsomeheadspace.headspace|Headspace|
    health|de.komoot.berlinbikeapp|komoot|
    health|com.alltrails.AllTrails|AllTrails|All Trails
    health|fi.polar.polarflow|Polar Flow|
    health|com.withings.wiScaleNG|Withings|
    health|fr.doctolib.www|Doctolib|
    smarthome|com.google.Chromecast|Google Home|
    smarthome|com.amazon.echo|Amazon Alexa|Alexa
    smarthome|com.sonos.SonosController2|Sonos|
    smarthome|com.ring|Ring|
    smarthome|com.nestlabs.jasper.release|Nest|
    smarthome|de.avm.MyFRITZ|MyFRITZ!App|MyFritz
    smarthome|com.tuya.smartlife|Smart Life|SmartLife
    smarthome|com.irobot.home|iRobot|Roomba
    smarthome|com.ecobee.athenamobile|ecobee|
    smarthome|com.ikea.tradfri.lighting|IKEA Home smart|IKEA Home
    smarthome|com.xiaomi.mihome|Xiaomi Home|Mi Home
    maps|com.voiapp.voi|Voi|
    authenticators|com.commerzbank.photoTAN|Commerzbank photoTAN|photoTAN
    """
}
