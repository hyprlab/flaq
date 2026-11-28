/* Files, sealed in the browser before upload and opened after download
 * (docs/ENCRYPTION.md#files): attaching them in the composer (uploads,
 * dropzone, fileprep), drawing them in messages (attachments, players,
 * filecard), the image viewer (lightbox) and a conversation's list of files
 * (filelist); fileopen fetches, opens and keeps them. Imported before the
 * composers are made, so their "composer:tools" hooks are in place. */
import "./uploads.js";
import "./dropzone.js";
import "./attachments.js";
import "./lightbox.js";
import "./filelist.js";
