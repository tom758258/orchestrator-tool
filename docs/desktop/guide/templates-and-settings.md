# Templates and Preferences

<!-- help-source -->

## Create, open and save templates

The application starts with a blank Untitled template. Use **New Template** to create a new one, **Open Template** to load an existing one, and **Save Template** to save the current template.

The **Template** label shows an asterisk when the saved Template has changed. Before creating or opening a Template, or closing the main application, choose **Save and Continue**, **Discard and Continue**, or **Cancel**. Saving first uses the usual save dialog; canceling the destination, declining overwrite, or a save error keeps the current work open. Open asks this question before showing its file picker, including opening the same file. If the subsequent operation is canceled or fails, uncommitted changes and the latest results stay available; if saving already succeeded, that saved file remains. The Template and any open Example are saved independently; unsaved teaching or editor changes may need a separate confirmation.

If the Example session has closed but the application cannot finish closing, an export whose permanent execution files were confirmed is installed with its exported paths. If the original execution files were discarded and cannot be confirmed usable, saving, editing and running that Template are paused with an explanation. Open the saved Template or another Template, create a new Template, or retry closing.

## Find and open examples

Select **Example Library** at the top right of the main window (beside **Help**) to open the library. While an Example is open, the docked reader's first button is also **Example Library**, so you can reopen the same library without scrolling back to the top of the main window; both entries open the same library under the same conditions, and closing the library returns focus to the entry you opened it from. All Example actions live there: creating an Example from the current Template using the title bar, and — while an Example is in use — continuing to read it, editing, saving, exporting and closing it. The actions in the **In use** area always apply to the Example currently open, while **Load Template Only** and **Open Example** at the bottom apply to the entry selected in the list; selecting an entry does not change the Example in use. An asterisk beside **Examples** and beside the current name means the Example has unsaved changes, independently of the Template asterisk. **Built-in** includes official single-instrument and multi-instrument Integration Examples, each in English and Traditional Chinese. Use **Built-in Example language** to choose an edition. The built-in originals are available offline. Open one, then use **Edit Example** and **Save Example** to keep your own copy.

Use **Add Folder** for local or shared folders. The library searches their subfolders for `.example` archives. Use **Rename Library** to change the display name, **Open Folder** to view the source in the file manager, and **Remove Folder** to remove it from the library. Removing a source leaves its files in place. Desktop remembers the folder list. Use **Refresh** to rescan or **Cancel Scan** to stop after the current package.

Select **All Sources** to search and filter built-in Examples and all saved folders together, or select one source to search it alone. Search by title, description, category, tags or tool names, and narrow the results using Tool, category and difficulty together. Choose Single Instrument or Multi-Instrument Integration in the category filter for the corresponding official Examples. The Tool filter includes any Example using that tool, including integrations; for instance, selecting Wavegen with Multi-Instrument Integration finds Wavegen integrations. Categories and available difficulty options come from the loaded entries. Switching the built-in Example language clears the category filter and the current list selection. The search text stays in place, along with any Tool and difficulty filters that are still available. The Example already in use stays open. User-created Examples retain their own categories, titles and tags. Results in **All Sources** show their source. Choose a folder path without symbolic links or junctions. The library skips links and junctions found during a scan and reports how many it skipped.

Choose **Open Example** for the Workflow and its teaching document, or **Open Example File…** to browse directly to an archive. Choose **Load Template Only** for the Workflow alone. This closes the teaching document of the previous Example. When it needs execution files, choose a new Template filename and keep the exported resource folder alongside the JSON. You can reopen the Template independently after restarting Desktop.

The library has three independently scrollable areas: sources on the left, compact results in the middle and the selected Example’s full details on the right. Selecting a result updates the details, not the open Example or the current Workflow. In All Sources, the source name distinguishes matching titles; external Example details show the complete file path. On smaller windows, expand Library Sources when needed and use Example results and Example Details to switch views on narrow windows. Searching and selecting do not change the size of the list. If you cancel opening, loading, saving or exporting, the library stays open with your selections and filters. If an operation fails, the library shows the error so you can retry there.

## Create and read an Example

An `.example` file combines a Template with instructions, pictures, attachments and the files needed by Serial Send File. Loading or previewing it does not start external tools, run the Workflow or connect to instruments. If Setup is open when you load an Example, the main window switches to Workflow. Open Setup or select a step that needs tool information to query tool capabilities.

1. Open the **Example Library** and select **Create Example from Current Template** to use the current Workflow, including unsaved edits. Review the listed Send File paths before allowing copies. To open an existing package, select it in the library or use **Open Example File…**.
2. In **Edit Example**, select **Document settings** in the structure tree to change the title, description, cover and other details. Select a component or drag it into the document. Edit text and tables directly, then adjust layout and appearance in **Properties**. A selected container receives new items. Choose **English**, **繁體中文** or **Custom language** in document settings. Enter a code such as `ja` for a custom language. Field descriptions show applicable defaults and limits.
3. Use the move buttons, right-click menu or Alt with the arrow keys to reorder or nest items. With focus outside text fields, use Ctrl+C and Ctrl+V to copy and paste, Ctrl+D to duplicate, or Delete to remove. Use **Undo** and **Redo**, or Ctrl+Z and Ctrl+Y in document editing fields, for recent changes. The history is limited and resets when switching packages, starting or ending a run, or applying a changed set of Workflow execution dependencies.
4. **Preview** shows the draft. **Apply** updates the current Example and reader in memory. **Cancel** returns to the last applied version. **Save Example** applies the changes and writes the package. An asterisk indicates unsaved changes. If writing fails, retry saving the applied version. Saving a Template and saving an Example are separate actions. Changing an execution resource leaves the standalone Template unsaved until **Save Template** succeeds.

If Example controls are unavailable and an error appears, select **Retry** in that window. Finish choosing a file in the main window before applying edits in the editor. If the editor cannot close, your draft and undo history remain available.

The reader docks on the right side of the main window. Its top row holds **Example Library**, **Undock**, **Collapse** and **Reading settings**; the next row holds **Contents**, the previous/next chapter arrows, and search (with Enter and Shift+Enter, and the match count). **Collapse** hides the reader and leaves a **Show Example** tab at the center of the right edge; select the tab to continue at the same reading position. **Continue Reading** in the Example Library also reopens it. When the reader is in a separate window there is no tab in the main window.

Open **Reading settings** in the reader to adjust how you read:

- **Reading width** (docked reader only): **Narrow (360 px)**, **Medium (default, 440 px)** or **Wide (720 px)**. The change applies immediately and keeps your chapter, search results and reading position; if the main window has less room, the existing maximum width still applies. The choice is kept while Desktop stays open — including collapsing, undocking and docking again — but is not stored for the next launch.
- **Auto Follow**: automatically jump to the teaching content for the step, tool, or chart selected in the main window (see Workflow references below).

Select **Undock** for a separate reader window, or **Dock** in that window to return. The detached window is resized like any other window, so it has no reading-width choice and no **Example Library**, **Collapse** or **Undock** button; it keeps **Reading settings** with **Auto Follow**, **Contents**, chapter arrows and search. Closing the detached reader hides it; use **Dock** to return to the main window. Switching reader windows preserves the current search result and reading position. Links copy their addresses. Code and attachments never run.

In the library's **In Use** area, select **Close Example** to close the reader and editor. If the Workflow does not use execution files from the package, it continues as a regular Template: your Workflow edits, settings, charts and latest run remain in the main window. Confirm before discarding unsaved Example edits, or cancel and use **Save Example…** to keep them. If the Workflow uses execution files from the package, choose how to close instead of being required to save: **Save and keep Workflow** asks for a new Template filename, saves a JSON Template and permanent copies of the needed files, and updates the current Workflow to use those copies (keep the exported resource folder alongside the JSON); **Close and discard Workflow** closes without saving and returns to a new blank Template, clearing charts and the latest run, as **New Template** does; **Cancel** — including pressing Escape or closing the prompt — keeps the Example, Workflow, charts and latest run unchanged. Cancelling the filename choice or a failed save also keeps the Example open so you can retry. If a staged execution file has been deleted or cannot be read, the prompt says so: saving cannot preserve it until the file is restored, but you can still cancel or close and discard the Workflow. The library stays open after closing, ready to choose the next Example. If the reader or editor fails to close, select **Retry** in the library to finish closing that window without repeating the save or discard. **Close Example** is unavailable during a run.

### Export a teaching document to HTML

With an Example open, choose **Export HTML…** and select a separate file from the opened or last saved Example package. Only an existing HTML file can be replaced after confirmation; an Example package or other non-HTML file (including XML, SVG and comment-only files) is rejected and left intact. HTML includes visible teaching content, inline images and drawings, and Workflow and Chart settings. The document lists attachment paths relative to the package and their sizes. Share the single HTML file for offline reading in a browser. It does not include execution files or run results. External links open only when selected. Use **Save Example** when you need to edit the package later.

### Workflow references

Add **Step Reference**, **Workflow Overview**, **Tool Reference** or **Chart Reference** from the component toolbox. Choose the target and visible configuration fields in Properties. An overview can show the complete Workflow or selected branches. Author notes and expected result text or pictures remain separate from configuration and measured results. The reader follows current Workflow settings, while teaching edits appear after Apply.

Rename or move an existing Step without losing its Reference. Deleting a target leaves its Reference unavailable; reusing a former ID does not reconnect it. Use **Relink target**, **Convert to text** or **Remove reference** in the editor. In the reader, use **Go to Workflow Step**, **Go to Tool Settings** or **Go to Chart** to navigate in the main window. Selecting a step name in a Workflow Overview also opens that step. Automatically generated tool settings, step parameters, data sources (for example, "value from step 3") and chart settings are shown as readable text in both languages and in the exported HTML. Authors can give any of the four reference types a **Teaching title** shown instead of the component name (leave it empty to keep the localized name; it never renames the Tool, Step or Chart), and a Step Reference can carry a **Step summary** that the Workflow Overview shows under that Step's name. References present in teaching order: title, author note, the selected settings or overview, navigation, then a chart's expected result and picture. **Auto Follow** is on by default each time an Example is opened: selecting a Step in the Workflow, or clicking a Tool or Chart title or expanding it yourself, moves the reader to the first visible matching Reference; choose another matching Reference if necessary. Chart following requires **Save charts with template** to be enabled. Collapsing, editing values, chart zoom and pan, and Run progress do not follow. Turn **Auto Follow** off in **Reading settings** to read without following; the choice is kept while the same Example stays open (including collapse, undock and dock), and opening an Example again turns it back on. Going from the reader to a Step, Tool or Chart never moves your reading position.

Run the Workflow and add or edit Charts in **Output**. Enable **Save charts with template** to make Charts with valid sources available for Chart References. If an Output or Background Measurement is renamed or removed, repair the Chart in **Output** before selecting it as a reference target. You can edit notes and references to Charts already saved with the Example before running. **Go to Chart** opens Output and scrolls to the Chart when run results are available. If there are no results, Output prompts you to run the Workflow.

### Graphic canvas

Add **Graphic canvas** from the Graphic section of the component toolbox to draw a wiring or setup diagram, or to annotate a picture. A new canvas is a blank **Diagram**; use **Set background image** (or choose a background image in Properties) to switch to **Annotation** over a picture. The background fit can be **Contain**, **Cover** or **Stretch**, and a locked background cannot be replaced, removed or refitted until it is unlocked. Removing the background returns the canvas to Diagram mode and keeps the drawn objects.

Select the canvas to open its tools: **Select**, **Text**, **Rectangle**, **Ellipse**, **Line**, **Arrow**, **Image** and **Freehand**. Drag on the canvas to place a shape, or click to place a default size. Double-click text to edit it. Drag to move objects and use the handles to resize or rotate; the arrow keys nudge the selection. **Zoom in**, **Zoom out** and **Fit** only change the editing view, never the stored drawing. The canvas has a fixed logical width and height, adjustable in Properties, and scales as a whole in the reader.

Use the **Layers** list to reorder objects toward the front or back, hide or show them, and lock them against accidental moves. Select several objects to **Group**, align them, duplicate or delete them; double-click a group to edit inside it and press Escape to leave. **Ungroup** keeps every object's position and applies the group's opacity to each object, so overlapping objects in a semi-transparent group may look different after ungrouping. Object properties such as opacity, fill, stroke, text style and position are edited in **Properties**. Paste or drop a picture onto the canvas, import one with the **Image** tool, or add an existing resource picture; the original picture file is kept in the package and managed in **Resources** like other pictures. Drawing edits share the document **Undo** and **Redo** history. A canvas can contain at most 1,000 objects. The diagram is teaching material only; it does not verify real wiring.

### Pictures, attachments and dependencies

Paste a picture, drop a local file, or use **Resources** to add, replace, rename or save a copy. PNG, JPEG, BMP, GIF and WebP pictures are limited to 20 MiB and 16 million pixels. Preview shows the first frame and keeps the original file. When renaming, keep image formats unchanged and execution files under resources/. Avoid conflicts with existing file or folder names. Only unused files can be removed. Check **Used by (draft and applied Workflow)** before confirming bulk removal. Pending changes in the main Workflow are shown separately; apply those changes before removing a formerly required execution resource.

During a run you can read or edit instructions. Wait until the run finishes before changing execution files, applying edits, saving the Example or switching Workflows. **Save Template** exports the current Workflow separately. Choose a new destination and keep its exported dependency folder with the JSON file. Enable **Save charts with template** to include charts that the instructions reference. Removing a referenced chart or clearing this option triggers a warning before applying the change. Cancel to keep the previously applied Example.

## What is saved?

| Data | Storage |
| --- | --- |
| Template name, Tool Instances, Tool Setup, Workflow | Template |
| FG/BG Interaction and Data Buffer settings | Template (required even when disabled) |
| Chart definitions/settings | Optional; only with Save charts with template |
| External tool EXE paths | Local computer |
| Live Resources, VISA Backend and last-known device identity | Local computer |
| Language, appearance, Step Display Density | Local preferences |
| Simulation/Live mode, Last Run, Run ID and results | Temporary |
| Data Buffer contents and status | Temporary |
| Unsaved Charts, interactive zoom/pan | Temporary |
| Workflow Chart Options (Sampling, Preserve Significant Changes, Show Significant Change Markers, Fit Data) | Temporary |
| Loading/error state, dialogs, export destinations, Powers runtime authorization | Not saved in templates |

### Move a template to another computer

If you send a Template from computer A to computer B, your colleague receives the instances, instrument settings and workflow. They must configure the EXE paths and any Live Resources for their own computer. Templates do not carry measured data; export results separately.

### Older template compatibility

The current template requires explicit FG/BG Buffer settings even when disabled. Older templates missing the required settings are rejected; no migration or automatic defaults are provided.

## Language and appearance

- The globe button near **Appearance** shows **English** or **繁體中文**.
- Click it once to switch the entire Desktop immediately without losing your edits, run, or results. Your choice is remembered on this computer.
- On first launch, Traditional Chinese WebView languages (`zh-TW` or `zh-Hant`) select Traditional Chinese; other languages use English.
- Language and appearance are independent preferences and are not saved in Templates or exported data.
- Names and values you enter, technical identifiers, and original diagnostic details retain their contents.

**Help** opens the offline guide in the current Desktop language. After changing
language or appearance, click **Help** again to update its existing window.
The window title follows the selected language as well.
The guide retains its chapter navigation and has no separate language selector.

The **Appearance** control supports **System**, **Light**, and **Dark**. The
theme choice is a Desktop preference. It is not part of the Template
contract.

Refresh re-queries capabilities, including when an executable is replaced at the same path. It retains Tool Setup drafts and reloads saved Live Resource and backend settings. An unsaved Example Library folder preference remains usable for this session; a save failure is shown until a later successful preference write.
