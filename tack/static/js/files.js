/* Files: attaching them in the composer (uploads, dropzone), drawing them
 * in messages (attachments), the image viewer (lightbox) and a
 * conversation's list of files (filelist). Imported before the composers
 * are made, so their "composer:tools" hooks are in place. */
import "./uploads.js";
import "./dropzone.js";
import "./attachments.js";
import "./lightbox.js";
import "./filelist.js";
