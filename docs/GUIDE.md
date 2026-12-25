# Using Jarvis

For the owner of the iPhone. Installing: [INSTALL.md](INSTALL.md). **Jarvis has not run on a real iPhone yet**; what is marked *(phone test)* is only certain once you have run Control > [Phone test](PHONE-TEST.md).

## Before a task

Two things must be there; Ask says so when one is missing, and Control > Setup shows how to get it.

- **The runner**, the second app: it reads the screen and taps. Open it once by its icon, enter the passcode if asked; it goes to the background by itself. Again after a restart of the iPhone and after about 8 hours *(phone test)*.
- **A model** (Control > On-device model). It decides what to do. One that runs on the iPhone sends nothing anywhere.

## Giving a task

Type it on **Ask**, or tap the microphone, speak, check the words, tap **Start**. Say what you would tell a person who holds your phone:

- "Turn on Dark Mode"
- "When is my next appointment?"
- "Open Messages and write to Sam: \"I am on my way\""

It works better when you name the app and the person, put exact words in quotation marks, and ask for one thing. For several things in a row make a workflow.

For ten minutes after a task you can go on from it in a few words: "No, the other Anna", "And tell Ben too", "Do it again for Friday".

Other ways in: Siri ("Ask Jarvis"), the Action Button, a Lock Screen widget, a button in Control Centre, the Shortcuts app, another device you paired. "Hey Jarvis" is off until you switch it on (Control > Voice). It then listens while Jarvis is open; a second switch, "Listen while I use other apps", costs battery, shows the orange dot all the time and ends when the phone locks. The line under the first switch says whether Jarvis hears you now, and why not; "Try it" beside it shows how clearly it hears "Hey Jarvis", and starts nothing. The phrase of a skill or a workflow works after "Hey Jarvis" too ("Hey Jarvis, goodnight"). Others can say it as well, and nobody can tell from a voice whose it is: a task started that way asks before it types anything, before every Shortcut, and also where you have switched a question off. So does a workflow, except that it types what you wrote into its steps without asking.

## Vocal Shortcuts

A part of iOS, not of Jarvis: the iPhone performs an action when you say a word or make another sound you chose. Apple says that it can help people whose speech is not typical but who can make certain sounds reliably, and that the sound is processed on the iPhone.

1. Settings > Accessibility > Vocal Shortcuts. Tap **Set Up** (for another one **Add Action**), then **Continue**.
2. Choose the action. For a request to Siri tap **Siri Request** and enter it, here "Ask Jarvis".
3. Enter your phrase, then say it aloud as the iPhone tells you.

While Vocal Shortcuts is on it uses the microphone, and a sign in the status bar shows that. You turn it off, and delete one with **Edit**, on the same page. (From [Apple's guide](https://support.apple.com/guide/iphone/use-vocal-shortcuts-iph7f242ea2c/ios); not tried with Jarvis yet.)

## While it works

Jarvis opens the apps and taps in them like you. **Leave the screen alone meanwhile.** Open Jarvis to see what it sees, where it taps and every step. The lock screen and the Dynamic Island show that a task runs, never what it is about.

**Something for afterwards?** Touch "Do this next" on the task's page and type it, up to three. The next one starts when the one before is done; with another app in front a notification says so 10 seconds ahead, with a button Stop. After a failure, a No or Stop the list waits for "Go on with the next one".

After a question, and after what you said aloud, Jarvis comes back to the front with the result. After "Play my playlist" the other app stays, and a notification says that Jarvis is done.

A call can stop Jarvis in the middle of a task. Some seconds after the call it comes back to the front and goes on *(phone test)*.

**To stop it:** Stop in Jarvis, or on the lock screen. If nothing else works, hold both volume buttons: that ends the runner.

A task ends by itself after 40 steps or 10 minutes (Control > Hard limits).

## When it asks

Before a step that sends, posts, calls, pays, buys, deletes, or changes a setting or an account, Jarvis stops and shows a picture of the screen with the button it wants to press, and what will be sent and to whom.

- **Read what stands there, not what you asked for.** The text on a page comes from others, and a model makes mistakes.
- Only a touch on this iPhone says yes. A voice never does.
- **Decline** if anything is wrong. Jarvis then looks for another way or ends.
- To look something up first, swipe the question down. It waits: touch "Jarvis waits for your answer" at the top of the page.
- Without an answer within 10 minutes the task ends.
- With "Face ID before payments, purchases and account changes" on (Control > Always ask before; off at first), Approve counts only after Face ID, Touch ID or your passcode. If that fails, the question stays.
- It also asks the first time it works in an app, opens links to a site or uses a connection. Control > **Apps**, "Allowed once", lists what you said yes to; "Ask again" takes a yes back.

Control > **How careful**: "Step by step" asks before every action that changes something. In **Apps** you set it for one app: Trusted, Guarded, Step by step, or Denied. Jarvis never opens a denied app; Wallet starts as denied. If one is open and you ask for something else, Jarvis goes to the Home Screen first, without reading it. For all apps of one maker, add the beginning of their IDs with a star, like `com.example.*`.

When you let Jarvis do more or ask less, let a device in or make a backup, iOS asks for Face ID or your passcode first, so nobody else can do it with your unlocked iPhone. More careful is always one touch.

## What it never does

It never enters a password, a passcode, a code from a message or card details, and keeps none. At a sign-in it stops and says so: sign in yourself, with Face ID, a passkey or a saved password, and it goes on.

## When the iPhone is locked

iOS lets no app work on a locked iPhone. A task waits up to 30 minutes for you to unlock and then goes on. For work while you are away from it there is **Away mode**: the screen is black, but **the iPhone stays unlocked, and whoever picks it up has everything on it**. At home or at your desk only, on the charger. Tasks and workflows run in it, and the screen is black again after them; opening Jarvis in the middle of one ends it.

## Skills, learned tasks, workflows

- **Learned tasks.** When a task went well, Jarvis remembers the steps and is faster next time. It still asks at the same points.
- **Skills** are tasks with a name and a phrase, for example "text {person} {message}". Make one with +, or save a finished task as a skill in Activity. A few come with Jarvis, for example "set a timer"; switch off or delete what you do not want.
- **Workflows** do several tasks in a row and start by hand, with a phrase, at a time or from Shortcuts. Two examples to start from are on the empty page. **Times only work while Jarvis is open.** One that passed without a run stands in Activity, and the workflow's card has Run now. With "Say what came out" on a Notify step the notification has the answer of the task before it ("Weather: 12 degrees, rain"), as long as iOS hides previews on the locked iPhone. For one that always works, make an automation in the Shortcuts app that runs "Run Jarvis workflow". Before a workflow that starts by itself (or a task from another device) takes the iPhone out of your hand, a notification says so, 10 seconds ahead, with a button Stop. Below 10 percent battery without a charger neither of the two starts a workflow; a notification says so, and Run now still works.

## Without the screen

Control > **Connections**: Calendar, Reminders, Contacts, alarms, and Shortcuts you name. With these Jarvis needs one step where the screen takes many. All are off until you switch them on.

## From another device

Control > **Remote control**, same Wi-Fi, while Jarvis is open on this iPhone. Tap **Pair a device**: it shows a code, good for 5 minutes. On the other iPhone, in Jarvis: Control > Remote control > **Control another phone**, tap this iPhone in the list and scan the code, or type it. (iOS's own Camera app cannot use it.) Then compare the six digits on both. Jarvis tells you of every device that was let in; one you do not know, remove there. You decide per device whether it may start tasks, read what Jarvis writes, or watch a drawing of the screen; never pictures, passwords or the lock screen. A device that may start tasks also sees the names of your skills and workflows, and can run them. What each device did is under **What devices did**. While Jarvis waits for you (Face ID, a password, a purchase) a device learns only that it waits, and it is shown nothing of an app you set to Denied. Paying, buying, deleting, sign-ins and account changes are always approved on this iPhone. A task from another device asks before every Shortcut, and also where you have switched a question off.

## What is kept

On this iPhone only: your rules, skills, workflows, learned tasks, what you typed to be done next, and the last 200 tasks with how they ended (Activity). Touch one there to read its answer again and, for the last 50, what Jarvis did step by step. Those steps name the buttons and fields it used; what was typed or answered is there only as a length. "Share these steps" makes a text file of them, without the task's words and its answer. Pictures of the screen are never stored. A password, code or card number in your words or in an answer is not kept either: "(hidden)" stands there, or the whole entry is called "A private task". Hold a past task, or open it, to delete it; "Delete all past tasks" is at the end of Activity. Control > **Backup** makes one file of it (the past tasks only when you switch them on, and without their steps); make one before the 7 days of the signature are over. Skills and workflows come out of a file switched off. When you switch one on for the first time, Jarvis shows its words: read them, from then on they count as yours.

## Before an iOS update

After an update the runner may not start until your computer has helped it. So choose the day yourself.

- Left alone, an iPhone can install an update overnight. To stop that: Settings > General > Software Update > Automatic Updates, under iOS Updates turn off **Automatically Install**. Then install updates yourself, and soon: they also close security holes.
- Make a backup: Control > **Backup**.
- Have the computer at hand that you installed Jarvis with. A Mac needs an Xcode that knows the new iOS, and that Xcode may need a newer macOS. With iloader, wait a week after the update came out if you can: until then there may be no files for the runner.
- Afterwards open the runner. If it does not answer, Jarvis says that iOS was updated, and Control > Setup has the steps ([the same in INSTALL](INSTALL.md#after-an-ios-update)).

## When something goes wrong

| You see | Do |
|---|---|
| A task that does not start | The reason stands on Ask. Control > Setup leads you through it. |
| It taps the wrong thing | Stop. Say the task again, with the app's name and the exact words on the button. |
| It gives up | It says why. Do that one step yourself, then "go on with …" as a new task. |
| It asks too often | Apps > the app > Trusted. It still asks before it sends, pays, buys, deletes, posts or calls. |
| It repeats something wrong | Activity > Learned tasks: delete it there. |
| The runner | [What the messages mean](INSTALL.md#what-the-messages-mean) |
