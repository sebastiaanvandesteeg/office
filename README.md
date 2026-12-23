# The Office

A local app that shows your agents at work. Each agent runs on Claude, on GitHub Copilot, on OpenAI or on a local model through Ollama, and has its own project, conversation and tile. You see who works, who waits for you, and who has a note for you.

## Start

Build the program first. See [Build](#build). Then start it:

```powershell
.\target\release\office.exe
```

The office opens in its own window. Click "Add an agent", or ask the general chat to set one up.

A Claude agent uses the login of Claude Code on this computer, so it needs no API key. A Copilot agent uses the login of GitHub Copilot CLI, and an OpenAI agent uses your ChatGPT login. A local agent needs Ollama to run.

When you close the window, agents that work continue. An agent or a general chat that waits for your answer also keeps the program open. An agent with a timer does the same, and so does a notification that waits for your reply. Without them, the program stops about 20 seconds after you close the last window. Start `office.exe` again to get the window back.

Turn on "Start with Windows" in the settings of the office, at "Office", to keep your timers after a restart of the computer. The office then starts without a window when you sign in. Without a timer, it stops again after about a minute.

After an update, start `office.exe` as usual. The new version takes the place of the older one. If agents still work or wait for your answer, it asks you first.

## The Overview

Each tile shows the name of an agent, its state, its newest task, and the logo and name of its model. Point at the text for the current step and the folder. The picture is a world that fits the task. "Fix the login crash" opens the bug garden, and "Send the invoice" opens the market stall.

The app looks for words in the task, the job description and the name of the project folder. If another world fits better, choose it in the settings of the agent.

- An agent at work moves in a world with all its colors, and the tile shows how long the work takes.
- An agent that waits for your approval raises a hand, and the tile gets an orange edge.
- An agent without work sits down, and its world is blue.
- If the project has a pipeline, a small sign on the tile shows its state. A click on the sign opens the pipeline in your browser.

## The General Chat

The general chat is the text box at the bottom of the overview. Above the box you see your last two messages with their answers. The arrow or Escape closes the messages, and a new message opens them again.

The chat works only with your agents. It has no files, no commands and no web, so it gives the work on a project to an agent. For example:

- "Who works on the web shop?"
- "Let Sam write the tests for the cart."
- "Give Robin a timer: each workday at 08:30, look at the open issues."
- "Set up an agent for documentation, on Claude Haiku."

Choose its name and its model in "Settings". The chat runs on Claude, on OpenAI or on a local model. A click on the logo in the text box also opens the settings. The name can't be the name of an agent. If you choose another engine, the conversation stays, as it does for [an agent](#go-on-with-another-model). The pencil starts a new conversation.

The chat can give a task, read the last answer of an agent, stop an agent, set up an agent, remove an agent, and change these settings: the name, the job description, the engine, the model, the project folder, the permissions, the options and the timer. It can't change a look. When it removes an agent, the conversation goes to the archive and the files in the project folder stay.

The office asks you before each of these steps. The question shows the full task, or each setting with its old and new value. If the agent changed while the question was open, your approval does not count, and the chat must ask again. When you look at an agent, the button of the overview shows "!" for an open question.

Without a question, the chat sees the names, job descriptions, folders, models, permissions, timers and last requests of your agents. With Claude, that goes to Anthropic, and with OpenAI it goes to OpenAI. The last requests to local agents stay hidden from both.

The chat does not hear when an agent is ready. Look at the tile, or ask the chat.

## Notifications

Windows shows a notification when an agent has a question for you, or when an agent is ready. You get it only when the window of the office is not in front.

- A question has the buttons "Allow", "Allow from now on" and "No".
- If a step is too long for the notification, it has "Show me" in place of "Allow". Then you read the full step in the office first.
- For a change of a file, you see the name of the file and the number of lines.
- An agent that is ready shows the start of its answer. Write your reply in the box, and it goes to the agent as a message.

A click on the text opens the office at that agent. A question that you miss stays in the list of Windows until you answer it. The news of a ready agent stays there for 30 minutes, and the program stays open for your reply during that time. The notification goes away when you answer in the office.

"Settings" has a switch for each of the two, and a button that sends a test. If the test does not come, turn on "The Office" in the settings of Windows, at System, Notifications. "Do not disturb" also hides them. With `--no-window`, there are no notifications.

## An Agent

The channel "agent settings" has a menu with these parts:

| Part         | What you choose there                                                        |
| ------------ | ---------------------------------------------------------------------------- |
| Profile      | the name, and a job description such as "You review C# code."                |
| Look         | the figure, and the world on the tile                                        |
| Model        | the engine and the model                                                     |
| Project      | the project folder, and the account for the pipelines                        |
| Permissions  | what the agent can do without a question to you                              |
| Tools        | the internet, your MCP servers, and notes to other agents                    |
| Timer        | a task that comes back                                                       |
| Conversation | a new conversation, or the end of the agent                                  |

The line under each part shows your choice. After a change, a bar with "Save" and "Undo the changes" comes at the bottom. Your changes stay there when you look at another channel first.

"Choose a folder" opens the folder window of Windows. If you leave the folder empty, the office makes a new one.

The permissions are:

| Access                                | Files in the project | Commands |
| ------------------------------------- | -------------------- | -------- |
| Read files                            | read                 | none     |
| Read files, and ask before each change | asks for each change | asks     |
| Read and change files in the project  | reads and changes    | asks     |
| Approve everything                    | reads and changes    | runs     |

With "Approve everything", the agent never asks you. Commands can then change or delete files outside the project folder, so choose it only for work that you trust the agent with. You can turn it on while the agent works. A question that is open at that time still needs your answer. The deny rules in your Claude Code settings also stay. If a task goes wrong in the project folder, you can [undo it](#undo-a-task).

"Allow from now on" ends when you start a new conversation or change the agent.

The file tools of a local agent can't leave the project folder. A command that you approve can, so read it first. Claude Code also obeys the permission rules in your own settings, and it runs some commands that only read without a question.

Write tasks in the "tasks" channel, and start each one when you want. If the agent is at work, the next message waits in a queue.

Claude Code deletes a conversation that nobody used for some weeks. The agent then starts a new one with your last message, and the old text stays on the screen.

### GitHub Copilot

Choose "Copilot" at "Model". The office needs GitHub Copilot CLI, which also comes with Visual Studio Code. If you have no login yet, "Sign in" opens a window of Copilot. Do the steps there, and the office shows the models of your plan.

A Copilot agent asks you for approval in the same way as the other agents. The conversation goes to GitHub, and it uses the limits of your GitHub plan. The general chat does not work with Copilot.

If the office can't find Copilot, write its path at "Programs" in the settings of the office.

### OpenAI

Choose "OpenAI" at "Model". The office works with Codex, the program of OpenAI. The ChatGPT extension of Visual Studio Code includes Codex, and the office finds it there. If you have no login yet, "Sign in" opens the login of ChatGPT in your browser. The model "Automatic" is the one in your Codex settings.

The conversation goes to OpenAI, and it uses the limits of your ChatGPT plan. The overview shows the limit that is nearest to its end. Move the mouse to it to see your other limits, and when each one starts again. The office asks for the limits every ten minutes while its window is open, because you can also use your plan outside the office. With an API key, there are no limits to show.

The permissions are the same as for the other agents. Codex reads files with commands, so the office itself approves a simple command that only reads files in the project, or files that you added to a message. `Get-Content src/cart.rs` runs at once. A command with a variable, a block or a file outside the project waits for your approval. An agent that only reads files does not get such a command.

For two things, Codex does not ask the office:

- A command that you allowed in the rules of Codex runs without a question, also for an agent that only reads files. These rules are in the folder `.codex\rules` in your user folder.
- Codex can search the web. You see each search as a step in the conversation.

The general chat runs no commands and does no searches, so these two do not apply there.

"Stop" also ends the commands that the agent started, such as a web server for a test.

If the office can't find Codex, write its path at "Programs" in the settings of the office.

### Go On With Another Model

You can give an agent another model at any time, and the conversation stays. Choose it at "Model" in the agent settings. With your next message, the new model gets:

- your earlier messages with the paths of their files, and the notes that you gave
- the answers and the pages of the agent
- the names of the steps, and the files that changed
- the tasks that are not done yet

It does not get the thoughts and the results of the steps. If the conversation is long, the office leaves out the oldest steps first, and then the oldest messages. A local model uses at most a third of its context window for this.

When an agent reaches the limit of its plan, the error has a button for each other engine that you have, such as "Continue with Claude". A click changes the model, and the new one goes on with your last message.

The office never changes a model by itself, because the conversation then goes to another company. When you change a local agent to such a model, the office asks you first. To keep the old conversation on your computer, start a new one before the change.

Another project folder starts a new conversation.

### Undo A Task

After a task, the conversation shows how many files changed. Click the number to see the names.

"Look" shows the old and the new lines of these files. You see only what this task changed, also when you or the agent changed the files again later. You can look while the agent works, and the project does not need a repository. The view has the first 100 files. It has no lines of a picture, of another file that is not text, or of a file larger than 1 MB.

"Undo" first shows what happens to each file. After an undo, "Redo" makes the changes again, and your next message tells the agent which files went back.

The office saves the project folder before and after each task, so the first task in a large project waits some seconds. The copies are not in your own repository, and a project without a repository has an undo too. The office needs the program Git for this.

These things stay as they are:

- a file that changed again after the task. The window names it, so undo the newest task first.
- files outside the project folder, and files that Git ignores, such as `.env`
- commits and branches
- a folder in the project that has its own Git repository
- a file larger than 200 MB

A change that you make during a task counts as a part of that task. The same is true for another agent that works in the same folder.

A project with more than 100,000 files or 1 GB of data has no undo, and the conversation then tells you so. An agent with "Read files" changes nothing, so it has no undo either.

You can look at the last 50 tasks of a conversation, and undo them. A new conversation removes the copies.

### Pictures And Files In A Message

Click the plus next to the text box to add pictures and files. You can also paste a screenshot, or drop files on the window. A message can have 10 files. A file can have 20 MB, and all files of a message 40 MB together.

What the agent gets depends on the file:

- The model sees a picture directly. If a picture is larger than 2000 pixels or 3.5 MB, the window makes it smaller first.
- A text of at most 20,000 characters goes into the message.
- For a longer text and for each other file, such as a PDF, the agent gets the path. It can read these files without a question, although they are outside the project.

A local model can only read text files. It sees pictures only if the model can do that, such as Qwen 4. If it can't, the window tells you before you send the message.

Click a picture in the conversation to see it in its full size. The files go to the company of the model, the same as your text. When you start a new conversation or remove the agent, the office deletes its copies.

The general chat can't get files.

### Files And Links

Hold Ctrl and click a file in an answer, in a step or in the output of a command. Explorer opens with that file selected, and a folder opens itself. The office never starts the file, because a file can be a program.

A file name with dots under it is a file that the office found. The name can have a line number, such as `src/cart.rs:12`. A normal link opens in your browser.

### Pages

An agent answers with text. If you understand something better when you see it or try it, the agent can make a page and put it in its answer. It decides this itself, and you can also ask for it: "Show me two versions of this button."

There is no template. The agent writes the HTML, the styles and the scripts, so a page can be a drawing, an animation, a form, a chart or a small game. The office only gives it the colors and fonts of your theme. All agents and the general chat can make pages.

- **Pictures:** The agent can show a picture of the project, or one that you added to a message.
- **HTML files:** The agent can show an HTML file of the project itself, the same as in a browser.
- **Forms:** When you click the button of a form, your answers go to the text box. The agent gets them when you press Enter.

The buttons below a page save it as an HTML file that also works without the office, or open it in a large view. The general chat shows a button that opens the page.

A page runs in a closed frame. It can't read the office, your files or other pages, and it has no internet. So a picture from a website does not show. A link opens in your browser after you click it. If a script makes the address of a link, you see the address first.

A picture or an HTML file must be in the project folder. An agent with "Approve everything" can also show one from another folder. The page has a copy, so it stays the same when the file changes.

The agents read their instructions for pages in [src/page.md](src/page.md). Change that file and build again if you want other pages.

### The Internet

Turn on "Can use the internet" in the settings of a local agent. The agent can then open pages and search the web. It asks you before each page and each search, also with "Read files". With "Approve everything", it never asks.

"Allow this site from now on" is for all pages of that site, and "Allow all searches from now on" is for each search.

The office opens the pages itself, without your name or your logins. The conversation stays on your computer.

The agent can't open addresses on this computer or in your local network, and it reads only text. It can't use a page that needs a login or a browser.

A page can contain text that tries to give orders to the agent. The agent gets the instruction to ignore that, but a model can make mistakes. So be careful with this option together with "Approve everything".

Without the option, an agent can still reach the internet with a command that you approve. A Claude agent uses the web tools of Claude Code.

### The Search Hook

A search runs your own script: `search.ps1` in `C:\Users\<you>\.office`. The office makes this file when it is not there. The script gets the search words in `$env:SEARCH_QUERY`, and writes the results as JSON:

```json
[{ "title": "Rust", "url": "https://rust-lang.org/", "content": "Some words of the page" }]
```

The agent gets the first 6 results. The script can also write plain text. To report a problem, use `throw`. The office stops a script after 60 seconds.

The first version uses [Parallel](https://docs.parallel.ai/integrations/mcp/search-mcp), which needs no login for light use. The search words go to search.parallel.ai, and the terms of Parallel let them train their models with these words. So say no to a search with private text.

To use another service, change the file. The next search uses your version. For example, this script searches with your Claude Code login. It is slower, and it uses your Claude limits:

```powershell
$job = 'Search the web once for the text you get. Answer with only a JSON array of at most 6 objects with title, url and content. The content is two sentences from that result.'
$answer = $env:SEARCH_QUERY | claude -p --model haiku --tools WebSearch --allowedTools WebSearch --strict-mcp-config --no-session-persistence --system-prompt $job
($answer -join "`n") -replace '(?s)^[^\[]*' -replace '(?s)[^\]]*$'
```

Ollama can also search. Run `ollama signin` once in a terminal, and choose Ollama at "Web search" in the settings of the office. There you can also do a test search.

## Git And Pipelines

When the project folder is in a Git repository, the agent gets the channel "git". The sidebar shows the repository, the branch, the changes and the pipeline.

In the channel you can:

- go to another branch, or make a new one
- read each change, and commit all changes
- fetch, pull and push
- open the merge request or the pull request of the branch
- open a pipeline to see its jobs

At a job that failed, "Ask Robin for the cause" gives the job to the agent, who then reads the log.

The agent knows the repository too. Its instructions say that it makes a new branch before it changes the main branch, and that it commits and pushes only when you ask for it. A model can make mistakes, so use a protected branch on the server for work that matters. A local agent asks you before it changes a branch, commits, pulls or pushes, except with "Approve everything".

### Accounts

To see pipelines, connect an account of GitLab, Azure DevOps or GitHub. Do it in the channel "git", or at "Accounts" in the settings of the office. Choose how you sign in:

- "Sign in with Git" uses the login that Git has for the server. If there is none, Git opens the page of the server.
- "Access token" is a token that you make on the server. The office only reads, so give the token no other rights.

| Server       | Rights of the token                     |
| ------------ | --------------------------------------- |
| GitLab       | `read_api`                              |
| Azure DevOps | Build (Read) and Code (Read)            |
| GitHub       | Actions (Read) and Pull requests (Read) |

An agent uses the account of the same server as its repository. With more accounts on one server, choose one at "Project" in the agent settings. "No account" turns the pipelines off for that agent.

The office asks the server nothing before you connect an account. While a pipeline runs for the agent that you look at, the office asks for its state each 15 seconds. In other cases it asks about once a minute. Without an open window, it does not ask.

## An Agent On A Timer

Turn on "Works on a timer" in the form of an agent. Then write down the task, and choose when the agent gets it:

- At fixed times: one or more times, on the days that you choose. For example Monday to Friday at 08:00 and 13:30.
- At an interval: a number of minutes, hours or days. The first task starts one interval after you save.

The task goes into the conversation as a message with the mark "From the timer". The tile shows the next moment. You can still send messages yourself, and the agent keeps one conversation for both.

The agent must be able to finish without you. With "Read files, and ask before each change", the task waits at the first question until you answer it. "Approve everything" never waits.

If the last timer task is not ready at the next moment, the agent skips that moment. If you gave the agent other work, the timer task comes after it.

The office must run for the timers. It stays open in the background after you close the window, and "Close the office" in the settings stops it. If a moment passes while the office is closed or the computer sleeps, the agent does the task once when the office runs again. With "Start with Windows" in the settings of the office, the office starts when you sign in. The first timer task then comes after 30 seconds, because the network and Ollama also need time to start. Without that setting, start `office.exe` yourself after a restart.

## Notes Between Agents

Agents don't know about each other. Each one has its own process, folder and conversation.

To share something:

- Click "Pass to another agent" at an answer.
- Or turn on "Can write notes to other agents". The agent then knows the names of the others, and nothing more.

The note waits with the other agent, who reads it after you click "Give". If a note goes from a local agent to a Claude agent, the office warns you that the text goes to Anthropic.

## Change The Look

The colors come from the Moba design system. "Settings" has the theme, the color of the buttons and the background of the overview. The theme "By the clock" is light by day and dark in the evening.

For all other styles, change `custom.css` in `C:\Users\<you>\.office`. The names that you can use are at the top of [web/style.css](web/style.css). Your styles also work in the pages of the agents. Reload the window with F5.

## Move Around

| Action                        | Result                                 |
| ----------------------------- | -------------------------------------- |
| Drag a tile                   | moves the agent to another place       |
| Alt with left or right arrow  | moves the selected tile                |
| Alt+1 to Alt+9                | opens an agent                         |
| Escape                        | goes back to the overview              |
| Ctrl with a click on a file   | shows the file in Explorer             |

## Speed Of A Local Agent

- Agents that use the same model share it in memory. Two different large models can be too much for your computer.
- The first message loads the model. "Keep a local model in memory" sets how long it stays there.
- A smaller context window is faster. When a conversation becomes too long, the model no longer gets the oldest part, and the office tells you.
- "Think before each answer" is off by default, because it is slower.

## Your Data

All data is in `C:\Users\<you>\.office`:

| Path          | Content                                          |
| ------------- | ------------------------------------------------ |
| `office.json` | the settings, the agents, their tasks and notes  |
| `custom.css`  | your own style                                   |
| `search.ps1`  | your search hook                                 |
| `desks`       | the current conversations                        |
| `pages`       | the pages that agents made                       |
| `files`       | the files that you added to a message            |
| `general`     | an empty folder in which the general chat runs   |
| `archive`     | old conversations, and those of removed agents   |
| `undo`        | the copies of your projects for the undo         |
| `projects`    | the folders that the office made                 |

The choice "Start with Windows" is in the registry of Windows, in the list of programs that start when you sign in.

Access tokens are not in these files. They are in the Credential Manager of Windows, with names that start with `TheOffice:`. "Disconnect" removes the token there.

The server accepts connections from this computer only, and refuses requests from other websites.

## Options

```powershell
office.exe --home D:\other-office --port 4600 --no-window
```

`--home` opens another office with its own agents. `--background` starts the office without a window, and Windows uses it for "Start with Windows". `--no-window` starts only the server, and the server then runs until you stop it.

## Build

```powershell
cargo build --release
```

```powershell
cargo test
```

With `cargo run`, the program reads the files in `web` again at each reload, so you can change the interface without a build.

The folders in `vendor` let the GNU version of Rust build this without Visual Studio. The comment in [vendor/windows-link-0.2/src/lib.rs](vendor/windows-link-0.2/src/lib.rs) tells you why.

| File                             | Subject                                                 |
| -------------------------------- | ------------------------------------------------------- |
| [src/office.rs](src/office.rs)   | the agents, conversations, approvals and notes          |
| [src/claude.rs](src/claude.rs)   | the Claude Code process of an agent                     |
| [src/copilot.rs](src/copilot.rs) | the Copilot process of an agent                         |
| [src/codex.rs](src/codex.rs)     | the Codex process of an OpenAI agent                    |
| [src/shell.rs](src/shell.rs)     | the check for commands that only read files             |
| [src/ollama.rs](src/ollama.rs)   | the conversation with a local model                     |
| [src/tools.rs](src/tools.rs)     | the file and command tools of a local agent             |
| [src/web.rs](src/web.rs)         | the pages and searches of a local agent                 |
| [src/git.rs](src/git.rs)         | the branches, changes and commits of a project          |
| [src/undo.rs](src/undo.rs)       | the copies of a project, and the undo of a task         |
| [src/added.rs](src/added.rs)     | the files that you added to a message                   |
| [src/hosts.rs](src/hosts.rs)     | the pipelines of GitLab, Azure DevOps and GitHub        |
| [src/accounts.rs](src/accounts.rs) | your logins on those servers                          |
| [src/files.rs](src/files.rs)     | the folder window, and files in Explorer                |
| [src/retell.rs](src/retell.rs)   | the earlier conversation, for another model             |
| [src/pages.rs](src/pages.rs)     | the pages that agents make, and the rules of their frame |
| [src/page.md](src/page.md)       | what the agents read about pages                        |
| [src/embed.rs](src/embed.rs)     | the pictures and other files of the project in a page   |
| [src/lead.rs](src/lead.rs)       | the general chat: its instructions and its tools        |
| [src/timer.rs](src/timer.rs)     | the timers                                              |
| [src/notify.rs](src/notify.rs)   | the notifications: when they come and what they say     |
| [src/toast.rs](src/toast.rs)     | the calls to Windows for the notifications              |
| [src/startup.rs](src/startup.rs) | the start of the office with Windows                    |
| [src/registry.rs](src/registry.rs) | small values in the registry of Windows               |
| [src/api.rs](src/api.rs)         | the web server, and the tools of the office for Claude  |
| [web/app.js](web/app.js)         | the overview and the conversations                      |
| [web/settings.js](web/settings.js) | the settings of an agent and of the office            |
| [web/git.js](web/git.js)         | the channel "git", and the accounts                     |
| [web/look.js](web/look.js)       | the lines that a task changed                           |
| [web/added.js](web/added.js)     | the files that you add to a message                     |
| [web/places.js](web/places.js)   | the files that you open with Ctrl and a click           |
| [web/base.js](web/base.js)       | what the other files of the interface share             |
| [web/page.js](web/page.js)       | the pictures, links and forms of the pages              |
| [web/page.css](web/page.css)     | the colors and fonts of the pages                       |
| [web/worlds.js](web/worlds.js)   | the pixel worlds, and the words that choose one         |
| [web/people.js](web/people.js)   | the pixel agents and their icons                        |
| [web/pictures.js](web/pictures.js) | the small pixel pictures in the settings             |
| [web/logos.js](web/logos.js)     | the logos of the models, and the names that choose one  |
