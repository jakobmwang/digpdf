// The declarations of the pdfium functions digpdf calls, with their types (pdfium-binaries chromium/7999,
// 153.0.7999.0), as pdfium's headers have them; a function the reader comes to need is added here.
#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code, unused_imports, clippy::upper_case_acronyms)]
use std::ffi::{c_char, c_int, c_long, c_short, c_uchar, c_uint, c_ulong, c_ushort, c_void};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct struct_FPDF_LIBRARY_CONFIG_ {
    pub version: c_int,
    pub m_pUserFontPaths: *mut *mut c_char,
    pub m_pIsolate: *mut c_void,
    pub m_v8EmbedderSlot: c_uint,
    pub m_pPlatform: *mut c_void,
    pub m_RendererType: FPDF_RENDERER_TYPE,
    pub m_FontLibraryType: FPDF_FONT_BACKEND_TYPE,
    pub m_BrotliEnabled: FPDF_BOOL,
}
impl Default for struct_FPDF_LIBRARY_CONFIG_ {
    fn default() -> Self { unsafe { std::mem::zeroed() } }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct struct__FPDF_SYSFONTINFO {
    pub version: c_int,
    pub Release: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO)>,
    pub EnumFonts: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, *mut c_void)>,
    pub MapFont: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, c_int, FPDF_BOOL, c_int, c_int, *mut c_char, *mut FPDF_BOOL) -> *mut c_void>,
    pub GetFont: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, *mut c_char) -> *mut c_void>,
    pub GetFontData: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, *mut c_void, c_uint, *mut c_uchar, c_ulong) -> c_ulong>,
    pub GetFaceName: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, *mut c_void, *mut c_char, c_ulong) -> c_ulong>,
    pub GetFontCharset: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, *mut c_void) -> c_int>,
    pub DeleteFont: Option<unsafe extern "C" fn(*mut struct__FPDF_SYSFONTINFO, *mut c_void)>,
}
impl Default for struct__FPDF_SYSFONTINFO {
    fn default() -> Self { unsafe { std::mem::zeroed() } }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct struct__FS_MATRIX_ {
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}
impl Default for struct__FS_MATRIX_ {
    fn default() -> Self { unsafe { std::mem::zeroed() } }
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct struct__FS_RECTF_ {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}
impl Default for struct__FS_RECTF_ {
    fn default() -> Self { unsafe { std::mem::zeroed() } }
}
#[repr(C)]
pub struct struct_fpdf_action_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_annotation_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_bitmap_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_clippath_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_bookmark_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_dest_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_document_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_font_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_link_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_page_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_pageobject_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_pathsegment_t { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_structelement_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_structtree_t__ { _opaque: [u8; 0] }
#[repr(C)]
pub struct struct_fpdf_textpage_t__ { _opaque: [u8; 0] }

pub type FPDF_LIBRARY_CONFIG = struct_FPDF_LIBRARY_CONFIG_;
pub type FPDF_RENDERER_TYPE = enum_anon_3;
pub type enum_anon_3 = c_int;
pub type FPDF_FONT_BACKEND_TYPE = enum_anon_4;
pub type enum_anon_4 = c_int;
pub type FPDF_BOOL = c_int;
pub type FPDF_SYSFONTINFO = struct__FPDF_SYSFONTINFO;
pub type FPDF_BYTESTRING = *mut c_char;
pub type FPDF_DOCUMENT = *mut struct_fpdf_document_t__;
pub type FPDF_PAGE = *mut struct_fpdf_page_t__;
pub type FS_RECTF = struct__FS_RECTF_;
pub type FPDF_BITMAP = *mut struct_fpdf_bitmap_t__;
pub type FS_MATRIX = struct__FS_MATRIX_;
pub type FPDF_PAGEOBJECT = *mut struct_fpdf_pageobject_t__;
pub type FPDF_ANNOTATION = *mut struct_fpdf_annotation_t__;
pub type FPDF_ANNOTATION_SUBTYPE = c_int;
pub type FPDF_TEXTPAGE = *mut struct_fpdf_textpage_t__;
pub type FPDF_STRUCTTREE = *mut struct_fpdf_structtree_t__;
pub type FPDF_STRUCTELEMENT = *mut struct_fpdf_structelement_t__;
pub type FPDF_WIDESTRING = *mut FPDF_WCHAR;
pub type FPDF_WCHAR = c_ushort;
pub type FPDF_FONT = *mut struct_fpdf_font_t__;
pub type FPDF_TEXT_RENDERMODE = enum_anon_2;
pub type enum_anon_2 = c_int;
pub type FPDF_CLIPPATH = *mut struct_fpdf_clippath_t__;
pub type FPDF_PATHSEGMENT = *mut struct_fpdf_pathsegment_t;
pub type FPDF_FORMHANDLE = *mut c_void;
pub type FPDF_DWORD = c_ulong;
pub type FPDF_LINK = *mut struct_fpdf_link_t__;
pub type FPDF_ACTION = *mut struct_fpdf_action_t__;
pub type FPDF_DEST = *mut struct_fpdf_dest_t__;
pub type FPDF_BOOKMARK = *mut struct_fpdf_bookmark_t__;

pub const DuplexFlipLongEdge: c_int = 3;
pub const DuplexFlipShortEdge: c_int = 2;
pub const DuplexUndefined: c_int = 0;
pub const FILEIDTYPE_CHANGING: c_int = 1;
pub const FILEIDTYPE_PERMANENT: c_int = 0;
pub const FLATTEN_FAIL: c_int = 0;
pub const FLATTEN_NOTHINGTODO: c_int = 2;
pub const FLATTEN_SUCCESS: c_int = 1;
pub const FLAT_NORMALDISPLAY: c_int = 0;
pub const FLAT_PRINT: c_int = 1;
pub const FORMTYPE_ACRO_FORM: c_int = 1;
pub const FORMTYPE_COUNT: c_int = 4;
pub const FORMTYPE_NONE: c_int = 0;
pub const FORMTYPE_XFA_FOREGROUND: c_int = 3;
pub const FORMTYPE_XFA_FULL: c_int = 2;
pub const FPDFANNOT_COLORTYPE_Color: c_int = 0;
pub const FPDFANNOT_COLORTYPE_InteriorColor: c_int = 1;
pub const FPDFBitmap_BGR: c_int = 2;
pub const FPDFBitmap_BGRA: c_int = 4;
pub const FPDFBitmap_BGRA_Premul: c_int = 5;
pub const FPDFBitmap_BGRx: c_int = 3;
pub const FPDFBitmap_Gray: c_int = 1;
pub const FPDFBitmap_Unknown: c_int = 0;
pub const FPDFDOC_AACTION_DP: c_int = 20;
pub const FPDFDOC_AACTION_DS: c_int = 18;
pub const FPDFDOC_AACTION_WC: c_int = 16;
pub const FPDFDOC_AACTION_WP: c_int = 19;
pub const FPDFDOC_AACTION_WS: c_int = 17;
pub const FPDFPAGE_AACTION_CLOSE: c_int = 1;
pub const FPDFPAGE_AACTION_OPEN: c_int = 0;
pub const FPDF_ANNOT: c_int = 1;
pub const FPDF_ANNOT_AACTION_CALCULATE: c_int = 15;
pub const FPDF_ANNOT_AACTION_FORMAT: c_int = 13;
pub const FPDF_ANNOT_AACTION_KEY_STROKE: c_int = 12;
pub const FPDF_ANNOT_AACTION_VALIDATE: c_int = 14;
pub const FPDF_ANNOT_APPEARANCEMODE_COUNT: c_int = 3;
pub const FPDF_ANNOT_APPEARANCEMODE_DOWN: c_int = 2;
pub const FPDF_ANNOT_APPEARANCEMODE_NORMAL: c_int = 0;
pub const FPDF_ANNOT_APPEARANCEMODE_ROLLOVER: c_int = 1;
pub const FPDF_ANNOT_CARET: c_int = 14;
pub const FPDF_ANNOT_CIRCLE: c_int = 6;
pub const FPDF_ANNOT_FILEATTACHMENT: c_int = 17;
pub const FPDF_ANNOT_FLAG_HIDDEN: c_int = 2;
pub const FPDF_ANNOT_FLAG_INVISIBLE: c_int = 1;
pub const FPDF_ANNOT_FLAG_LOCKED: c_int = 128;
pub const FPDF_ANNOT_FLAG_NONE: c_int = 0;
pub const FPDF_ANNOT_FLAG_NOROTATE: c_int = 16;
pub const FPDF_ANNOT_FLAG_NOVIEW: c_int = 32;
pub const FPDF_ANNOT_FLAG_NOZOOM: c_int = 8;
pub const FPDF_ANNOT_FLAG_PRINT: c_int = 4;
pub const FPDF_ANNOT_FLAG_READONLY: c_int = 64;
pub const FPDF_ANNOT_FLAG_TOGGLENOVIEW: c_int = 256;
pub const FPDF_ANNOT_FREETEXT: c_int = 3;
pub const FPDF_ANNOT_HIGHLIGHT: c_int = 9;
pub const FPDF_ANNOT_INK: c_int = 15;
pub const FPDF_ANNOT_LINE: c_int = 4;
pub const FPDF_ANNOT_LINK: c_int = 2;
pub const FPDF_ANNOT_MOVIE: c_int = 19;
pub const FPDF_ANNOT_POLYGON: c_int = 7;
pub const FPDF_ANNOT_POLYLINE: c_int = 8;
pub const FPDF_ANNOT_POPUP: c_int = 16;
pub const FPDF_ANNOT_PRINTERMARK: c_int = 22;
pub const FPDF_ANNOT_REDACT: c_int = 28;
pub const FPDF_ANNOT_RICHMEDIA: c_int = 26;
pub const FPDF_ANNOT_SCREEN: c_int = 21;
pub const FPDF_ANNOT_SOUND: c_int = 18;
pub const FPDF_ANNOT_SQUARE: c_int = 5;
pub const FPDF_ANNOT_SQUIGGLY: c_int = 11;
pub const FPDF_ANNOT_STAMP: c_int = 13;
pub const FPDF_ANNOT_STRIKEOUT: c_int = 12;
pub const FPDF_ANNOT_TEXT: c_int = 1;
pub const FPDF_ANNOT_THREED: c_int = 25;
pub const FPDF_ANNOT_TRAPNET: c_int = 23;
pub const FPDF_ANNOT_UNDERLINE: c_int = 10;
pub const FPDF_ANNOT_UNKNOWN: c_int = 0;
pub const FPDF_ANNOT_WATERMARK: c_int = 24;
pub const FPDF_ANNOT_WIDGET: c_int = 20;
pub const FPDF_ANNOT_XFAWIDGET: c_int = 27;
pub const FPDF_COLORSPACE_CALGRAY: c_int = 4;
pub const FPDF_COLORSPACE_CALRGB: c_int = 5;
pub const FPDF_COLORSPACE_DEVICECMYK: c_int = 3;
pub const FPDF_COLORSPACE_DEVICEGRAY: c_int = 1;
pub const FPDF_COLORSPACE_DEVICEN: c_int = 9;
pub const FPDF_COLORSPACE_DEVICERGB: c_int = 2;
pub const FPDF_COLORSPACE_ICCBASED: c_int = 7;
pub const FPDF_COLORSPACE_INDEXED: c_int = 10;
pub const FPDF_COLORSPACE_LAB: c_int = 6;
pub const FPDF_COLORSPACE_PATTERN: c_int = 11;
pub const FPDF_COLORSPACE_SEPARATION: c_int = 8;
pub const FPDF_COLORSPACE_UNKNOWN: c_int = 0;
pub const FPDF_CONSECUTIVE: c_int = 4;
pub const FPDF_CONVERT_FILL_TO_STROKE: c_int = 32;
pub const FPDF_DEBUG_INFO: c_int = 128;
pub const FPDF_ERR_FILE: c_int = 2;
pub const FPDF_ERR_FORMAT: c_int = 3;
pub const FPDF_ERR_PAGE: c_int = 6;
pub const FPDF_ERR_PASSWORD: c_int = 4;
pub const FPDF_ERR_SECURITY: c_int = 5;
pub const FPDF_ERR_SUCCESS: c_int = 0;
pub const FPDF_ERR_UNKNOWN: c_int = 1;
pub const FPDF_FILLMODE_ALTERNATE: c_int = 1;
pub const FPDF_FILLMODE_NONE: c_int = 0;
pub const FPDF_FILLMODE_WINDING: c_int = 2;
pub const FPDF_FONTBACKENDTYPE_FONTATIONS: c_int = 1;
pub const FPDF_FONTBACKENDTYPE_FREETYPE: c_int = 0;
pub const FPDF_FONT_TRUETYPE: c_int = 2;
pub const FPDF_FONT_TYPE1: c_int = 1;
pub const FPDF_FORMFIELD_CHECKBOX: c_int = 2;
pub const FPDF_FORMFIELD_COMBOBOX: c_int = 4;
pub const FPDF_FORMFIELD_COUNT: c_int = 8;
pub const FPDF_FORMFIELD_LISTBOX: c_int = 5;
pub const FPDF_FORMFIELD_PUSHBUTTON: c_int = 1;
pub const FPDF_FORMFIELD_RADIOBUTTON: c_int = 3;
pub const FPDF_FORMFIELD_SIGNATURE: c_int = 7;
pub const FPDF_FORMFIELD_TEXTFIELD: c_int = 6;
pub const FPDF_FORMFIELD_UNKNOWN: c_int = 0;
pub const FPDF_FORMFLAG_CHOICE_COMBO: c_int = 131072;
pub const FPDF_FORMFLAG_CHOICE_EDIT: c_int = 262144;
pub const FPDF_FORMFLAG_CHOICE_MULTI_SELECT: c_int = 2097152;
pub const FPDF_FORMFLAG_NOEXPORT: c_int = 4;
pub const FPDF_FORMFLAG_NONE: c_int = 0;
pub const FPDF_FORMFLAG_READONLY: c_int = 1;
pub const FPDF_FORMFLAG_REQUIRED: c_int = 2;
pub const FPDF_FORMFLAG_TEXT_MULTILINE: c_int = 4096;
pub const FPDF_FORMFLAG_TEXT_PASSWORD: c_int = 8192;
pub const FPDF_GRAYSCALE: c_int = 8;
pub const FPDF_INCREMENTAL: c_int = 1;
pub const FPDF_LCD_TEXT: c_int = 2;
pub const FPDF_LINECAP_BUTT: c_int = 0;
pub const FPDF_LINECAP_PROJECTING_SQUARE: c_int = 2;
pub const FPDF_LINECAP_ROUND: c_int = 1;
pub const FPDF_LINEJOIN_BEVEL: c_int = 2;
pub const FPDF_LINEJOIN_MITER: c_int = 0;
pub const FPDF_LINEJOIN_ROUND: c_int = 1;
pub const FPDF_MATCHCASE: c_int = 1;
pub const FPDF_MATCHWHOLEWORD: c_int = 2;
pub const FPDF_NO_CATCH: c_int = 256;
pub const FPDF_NO_INCREMENTAL: c_int = 2;
pub const FPDF_NO_NATIVETEXT: c_int = 4;
pub const FPDF_OBJECT_ARRAY: c_int = 5;
pub const FPDF_OBJECT_BOOLEAN: c_int = 1;
pub const FPDF_OBJECT_DICTIONARY: c_int = 6;
pub const FPDF_OBJECT_NAME: c_int = 4;
pub const FPDF_OBJECT_NULLOBJ: c_int = 8;
pub const FPDF_OBJECT_NUMBER: c_int = 2;
pub const FPDF_OBJECT_REFERENCE: c_int = 9;
pub const FPDF_OBJECT_STREAM: c_int = 7;
pub const FPDF_OBJECT_STRING: c_int = 3;
pub const FPDF_OBJECT_UNKNOWN: c_int = 0;
pub const FPDF_PAGEOBJ_FORM: c_int = 5;
pub const FPDF_PAGEOBJ_IMAGE: c_int = 3;
pub const FPDF_PAGEOBJ_PATH: c_int = 2;
pub const FPDF_PAGEOBJ_SHADING: c_int = 4;
pub const FPDF_PAGEOBJ_TEXT: c_int = 1;
pub const FPDF_PAGEOBJ_UNKNOWN: c_int = 0;
pub const FPDF_POLICY_MACHINETIME_ACCESS: c_int = 0;
pub const FPDF_PRINTING: c_int = 2048;
pub const FPDF_PRINTMODE_EMF: c_int = 0;
pub const FPDF_PRINTMODE_EMF_IMAGE_MASKS: c_int = 6;
pub const FPDF_PRINTMODE_POSTSCRIPT2: c_int = 2;
pub const FPDF_PRINTMODE_POSTSCRIPT2_PASSTHROUGH: c_int = 4;
pub const FPDF_PRINTMODE_POSTSCRIPT3: c_int = 3;
pub const FPDF_PRINTMODE_POSTSCRIPT3_PASSTHROUGH: c_int = 5;
pub const FPDF_PRINTMODE_POSTSCRIPT3_TYPE42: c_int = 7;
pub const FPDF_PRINTMODE_POSTSCRIPT3_TYPE42_PASSTHROUGH: c_int = 8;
pub const FPDF_PRINTMODE_TEXTONLY: c_int = 1;
pub const FPDF_REMOVE_SECURITY: c_int = 4;
pub const FPDF_REMOVE_SECURITY_DEPRECATED: c_int = 3;
pub const FPDF_RENDERERTYPE_AGG: c_int = 0;
pub const FPDF_RENDERERTYPE_SKIA: c_int = 1;
pub const FPDF_RENDER_DONE: c_int = 2;
pub const FPDF_RENDER_FAILED: c_int = 3;
pub const FPDF_RENDER_FORCEHALFTONE: c_int = 1024;
pub const FPDF_RENDER_LIMITEDIMAGECACHE: c_int = 512;
pub const FPDF_RENDER_NO_SMOOTHIMAGE: c_int = 8192;
pub const FPDF_RENDER_NO_SMOOTHPATH: c_int = 16384;
pub const FPDF_RENDER_NO_SMOOTHTEXT: c_int = 4096;
pub const FPDF_RENDER_READY: c_int = 0;
pub const FPDF_RENDER_TOBECONTINUED: c_int = 1;
pub const FPDF_REVERSE_BYTE_ORDER: c_int = 16;
pub const FPDF_SEGMENT_BEZIERTO: c_int = 1;
pub const FPDF_SEGMENT_LINETO: c_int = 0;
pub const FPDF_SEGMENT_MOVETO: c_int = 2;
pub const FPDF_SEGMENT_UNKNOWN: c_int = -1;
pub const FPDF_SUBSET_NEW_FONTS: c_int = 8;
pub const FPDF_TEXTDIR_AUTO: c_int = 1;
pub const FPDF_TEXTDIR_LTR: c_int = 2;
pub const FPDF_TEXTDIR_RTL: c_int = 3;
pub const FPDF_TEXTDIR_UNKNOWN: c_int = 0;
pub const FPDF_TEXTRENDERMODE_CLIP: c_int = 7;
pub const FPDF_TEXTRENDERMODE_FILL: c_int = 0;
pub const FPDF_TEXTRENDERMODE_FILL_CLIP: c_int = 4;
pub const FPDF_TEXTRENDERMODE_FILL_STROKE: c_int = 2;
pub const FPDF_TEXTRENDERMODE_FILL_STROKE_CLIP: c_int = 6;
pub const FPDF_TEXTRENDERMODE_INVISIBLE: c_int = 3;
pub const FPDF_TEXTRENDERMODE_LAST: c_int = 7;
pub const FPDF_TEXTRENDERMODE_STROKE: c_int = 1;
pub const FPDF_TEXTRENDERMODE_STROKE_CLIP: c_int = 5;
pub const FPDF_TEXTRENDERMODE_UNKNOWN: c_int = -1;
pub const FPDF_UNSP_ANNOT_3DANNOT: c_int = 11;
pub const FPDF_UNSP_ANNOT_ATTACHMENT: c_int = 16;
pub const FPDF_UNSP_ANNOT_MOVIE: c_int = 12;
pub const FPDF_UNSP_ANNOT_SCREEN_MEDIA: c_int = 14;
pub const FPDF_UNSP_ANNOT_SCREEN_RICHMEDIA: c_int = 15;
pub const FPDF_UNSP_ANNOT_SIG: c_int = 17;
pub const FPDF_UNSP_ANNOT_SOUND: c_int = 13;
pub const FPDF_UNSP_DOC_ATTACHMENT: c_int = 3;
pub const FPDF_UNSP_DOC_PORTABLECOLLECTION: c_int = 2;
pub const FPDF_UNSP_DOC_SECURITY: c_int = 4;
pub const FPDF_UNSP_DOC_SHAREDFORM_ACROBAT: c_int = 6;
pub const FPDF_UNSP_DOC_SHAREDFORM_EMAIL: c_int = 8;
pub const FPDF_UNSP_DOC_SHAREDFORM_FILESYSTEM: c_int = 7;
pub const FPDF_UNSP_DOC_SHAREDREVIEW: c_int = 5;
pub const FPDF_UNSP_DOC_XFAFORM: c_int = 1;
pub const FWL_EVENTFLAG_AltKey: c_int = 4;
pub const FWL_EVENTFLAG_AutoRepeat: c_int = 32;
pub const FWL_EVENTFLAG_ControlKey: c_int = 2;
pub const FWL_EVENTFLAG_KeyPad: c_int = 16;
pub const FWL_EVENTFLAG_LeftButtonDown: c_int = 64;
pub const FWL_EVENTFLAG_MetaKey: c_int = 8;
pub const FWL_EVENTFLAG_MiddleButtonDown: c_int = 128;
pub const FWL_EVENTFLAG_RightButtonDown: c_int = 256;
pub const FWL_EVENTFLAG_ShiftKey: c_int = 1;
pub const FWL_VKEY_0: c_int = 48;
pub const FWL_VKEY_1: c_int = 49;
pub const FWL_VKEY_2: c_int = 50;
pub const FWL_VKEY_3: c_int = 51;
pub const FWL_VKEY_4: c_int = 52;
pub const FWL_VKEY_5: c_int = 53;
pub const FWL_VKEY_6: c_int = 54;
pub const FWL_VKEY_7: c_int = 55;
pub const FWL_VKEY_8: c_int = 56;
pub const FWL_VKEY_9: c_int = 57;
pub const FWL_VKEY_A: c_int = 65;
pub const FWL_VKEY_Accept: c_int = 30;
pub const FWL_VKEY_Add: c_int = 107;
pub const FWL_VKEY_Apps: c_int = 93;
pub const FWL_VKEY_Attn: c_int = 246;
pub const FWL_VKEY_B: c_int = 66;
pub const FWL_VKEY_BROWSER_Back: c_int = 166;
pub const FWL_VKEY_BROWSER_Favorites: c_int = 171;
pub const FWL_VKEY_BROWSER_Forward: c_int = 167;
pub const FWL_VKEY_BROWSER_Home: c_int = 172;
pub const FWL_VKEY_BROWSER_Refresh: c_int = 168;
pub const FWL_VKEY_BROWSER_Search: c_int = 170;
pub const FWL_VKEY_BROWSER_Stop: c_int = 169;
pub const FWL_VKEY_Back: c_int = 8;
pub const FWL_VKEY_C: c_int = 67;
pub const FWL_VKEY_Capital: c_int = 20;
pub const FWL_VKEY_Clear: c_int = 12;
pub const FWL_VKEY_Command: c_int = 91;
pub const FWL_VKEY_Control: c_int = 17;
pub const FWL_VKEY_Convert: c_int = 28;
pub const FWL_VKEY_Crsel: c_int = 247;
pub const FWL_VKEY_D: c_int = 68;
pub const FWL_VKEY_Decimal: c_int = 110;
pub const FWL_VKEY_Delete: c_int = 46;
pub const FWL_VKEY_Divide: c_int = 111;
pub const FWL_VKEY_Down: c_int = 40;
pub const FWL_VKEY_E: c_int = 69;
pub const FWL_VKEY_End: c_int = 35;
pub const FWL_VKEY_Ereof: c_int = 249;
pub const FWL_VKEY_Escape: c_int = 27;
pub const FWL_VKEY_Execute: c_int = 43;
pub const FWL_VKEY_Exsel: c_int = 248;
pub const FWL_VKEY_F: c_int = 70;
pub const FWL_VKEY_F1: c_int = 112;
pub const FWL_VKEY_F10: c_int = 121;
pub const FWL_VKEY_F11: c_int = 122;
pub const FWL_VKEY_F12: c_int = 123;
pub const FWL_VKEY_F13: c_int = 124;
pub const FWL_VKEY_F14: c_int = 125;
pub const FWL_VKEY_F15: c_int = 126;
pub const FWL_VKEY_F16: c_int = 127;
pub const FWL_VKEY_F17: c_int = 128;
pub const FWL_VKEY_F18: c_int = 129;
pub const FWL_VKEY_F19: c_int = 130;
pub const FWL_VKEY_F2: c_int = 113;
pub const FWL_VKEY_F20: c_int = 131;
pub const FWL_VKEY_F21: c_int = 132;
pub const FWL_VKEY_F22: c_int = 133;
pub const FWL_VKEY_F23: c_int = 134;
pub const FWL_VKEY_F24: c_int = 135;
pub const FWL_VKEY_F3: c_int = 114;
pub const FWL_VKEY_F4: c_int = 115;
pub const FWL_VKEY_F5: c_int = 116;
pub const FWL_VKEY_F6: c_int = 117;
pub const FWL_VKEY_F7: c_int = 118;
pub const FWL_VKEY_F8: c_int = 119;
pub const FWL_VKEY_F9: c_int = 120;
pub const FWL_VKEY_Final: c_int = 24;
pub const FWL_VKEY_G: c_int = 71;
pub const FWL_VKEY_H: c_int = 72;
pub const FWL_VKEY_Hangul: c_int = 21;
pub const FWL_VKEY_Hanja: c_int = 25;
pub const FWL_VKEY_Help: c_int = 47;
pub const FWL_VKEY_Home: c_int = 36;
pub const FWL_VKEY_I: c_int = 73;
pub const FWL_VKEY_Insert: c_int = 45;
pub const FWL_VKEY_J: c_int = 74;
pub const FWL_VKEY_Junja: c_int = 23;
pub const FWL_VKEY_K: c_int = 75;
pub const FWL_VKEY_Kana: c_int = 21;
pub const FWL_VKEY_Kanji: c_int = 25;
pub const FWL_VKEY_L: c_int = 76;
pub const FWL_VKEY_LControl: c_int = 162;
pub const FWL_VKEY_LMenu: c_int = 164;
pub const FWL_VKEY_LShift: c_int = 160;
pub const FWL_VKEY_LWin: c_int = 91;
pub const FWL_VKEY_Left: c_int = 37;
pub const FWL_VKEY_M: c_int = 77;
pub const FWL_VKEY_MEDIA_LAUNCH_APP1: c_int = 182;
pub const FWL_VKEY_MEDIA_LAUNCH_APP2: c_int = 183;
pub const FWL_VKEY_MEDIA_LAUNCH_MEDIA_Select: c_int = 181;
pub const FWL_VKEY_MEDIA_LAUNCH_Mail: c_int = 180;
pub const FWL_VKEY_MEDIA_NEXT_Track: c_int = 176;
pub const FWL_VKEY_MEDIA_PLAY_Pause: c_int = 179;
pub const FWL_VKEY_MEDIA_PREV_Track: c_int = 177;
pub const FWL_VKEY_MEDIA_Stop: c_int = 178;
pub const FWL_VKEY_Menu: c_int = 18;
pub const FWL_VKEY_ModeChange: c_int = 31;
pub const FWL_VKEY_Multiply: c_int = 106;
pub const FWL_VKEY_N: c_int = 78;
pub const FWL_VKEY_NewLine: c_int = 10;
pub const FWL_VKEY_Next: c_int = 34;
pub const FWL_VKEY_NoName: c_int = 252;
pub const FWL_VKEY_NonConvert: c_int = 29;
pub const FWL_VKEY_NumPad0: c_int = 96;
pub const FWL_VKEY_NumPad1: c_int = 97;
pub const FWL_VKEY_NumPad2: c_int = 98;
pub const FWL_VKEY_NumPad3: c_int = 99;
pub const FWL_VKEY_NumPad4: c_int = 100;
pub const FWL_VKEY_NumPad5: c_int = 101;
pub const FWL_VKEY_NumPad6: c_int = 102;
pub const FWL_VKEY_NumPad7: c_int = 103;
pub const FWL_VKEY_NumPad8: c_int = 104;
pub const FWL_VKEY_NumPad9: c_int = 105;
pub const FWL_VKEY_NunLock: c_int = 144;
pub const FWL_VKEY_O: c_int = 79;
pub const FWL_VKEY_OEM_1: c_int = 186;
pub const FWL_VKEY_OEM_102: c_int = 226;
pub const FWL_VKEY_OEM_2: c_int = 191;
pub const FWL_VKEY_OEM_3: c_int = 192;
pub const FWL_VKEY_OEM_4: c_int = 219;
pub const FWL_VKEY_OEM_5: c_int = 220;
pub const FWL_VKEY_OEM_6: c_int = 221;
pub const FWL_VKEY_OEM_7: c_int = 222;
pub const FWL_VKEY_OEM_8: c_int = 223;
pub const FWL_VKEY_OEM_Clear: c_int = 254;
pub const FWL_VKEY_OEM_Comma: c_int = 188;
pub const FWL_VKEY_OEM_Minus: c_int = 189;
pub const FWL_VKEY_OEM_Period: c_int = 190;
pub const FWL_VKEY_OEM_Plus: c_int = 187;
pub const FWL_VKEY_P: c_int = 80;
pub const FWL_VKEY_PA1: c_int = 253;
pub const FWL_VKEY_Packet: c_int = 231;
pub const FWL_VKEY_Pause: c_int = 19;
pub const FWL_VKEY_Play: c_int = 250;
pub const FWL_VKEY_Print: c_int = 42;
pub const FWL_VKEY_Prior: c_int = 33;
pub const FWL_VKEY_ProcessKey: c_int = 229;
pub const FWL_VKEY_Q: c_int = 81;
pub const FWL_VKEY_R: c_int = 82;
pub const FWL_VKEY_RControl: c_int = 163;
pub const FWL_VKEY_RMenu: c_int = 165;
pub const FWL_VKEY_RShift: c_int = 161;
pub const FWL_VKEY_RWin: c_int = 92;
pub const FWL_VKEY_Return: c_int = 13;
pub const FWL_VKEY_Right: c_int = 39;
pub const FWL_VKEY_S: c_int = 83;
pub const FWL_VKEY_Scroll: c_int = 145;
pub const FWL_VKEY_Select: c_int = 41;
pub const FWL_VKEY_Separator: c_int = 108;
pub const FWL_VKEY_Shift: c_int = 16;
pub const FWL_VKEY_Sleep: c_int = 95;
pub const FWL_VKEY_Snapshot: c_int = 44;
pub const FWL_VKEY_Space: c_int = 32;
pub const FWL_VKEY_Subtract: c_int = 109;
pub const FWL_VKEY_T: c_int = 84;
pub const FWL_VKEY_Tab: c_int = 9;
pub const FWL_VKEY_U: c_int = 85;
pub const FWL_VKEY_Unknown: c_int = 0;
pub const FWL_VKEY_Up: c_int = 38;
pub const FWL_VKEY_V: c_int = 86;
pub const FWL_VKEY_VOLUME_Down: c_int = 174;
pub const FWL_VKEY_VOLUME_Mute: c_int = 173;
pub const FWL_VKEY_VOLUME_Up: c_int = 175;
pub const FWL_VKEY_W: c_int = 87;
pub const FWL_VKEY_X: c_int = 88;
pub const FWL_VKEY_Y: c_int = 89;
pub const FWL_VKEY_Z: c_int = 90;
pub const FWL_VKEY_Zoom: c_int = 251;
pub const FXCT_ARROW: c_int = 0;
pub const FXCT_HAND: c_int = 5;
pub const FXCT_HBEAM: c_int = 4;
pub const FXCT_NESW: c_int = 1;
pub const FXCT_NWSE: c_int = 2;
pub const FXCT_VBEAM: c_int = 3;
pub const FXFONT_ANSI_CHARSET: c_int = 0;
pub const FXFONT_ARABIC_CHARSET: c_int = 178;
pub const FXFONT_CHINESEBIG5_CHARSET: c_int = 136;
pub const FXFONT_CYRILLIC_CHARSET: c_int = 204;
pub const FXFONT_DEFAULT_CHARSET: c_int = 1;
pub const FXFONT_EASTERNEUROPEAN_CHARSET: c_int = 238;
pub const FXFONT_FF_FIXEDPITCH: c_int = 1;
pub const FXFONT_FF_ROMAN: c_int = 16;
pub const FXFONT_FF_SCRIPT: c_int = 64;
pub const FXFONT_FW_BOLD: c_int = 700;
pub const FXFONT_FW_NORMAL: c_int = 400;
pub const FXFONT_GB2312_CHARSET: c_int = 134;
pub const FXFONT_GREEK_CHARSET: c_int = 161;
pub const FXFONT_HANGEUL_CHARSET: c_int = 129;
pub const FXFONT_HEBREW_CHARSET: c_int = 177;
pub const FXFONT_SHIFTJIS_CHARSET: c_int = 128;
pub const FXFONT_SYMBOL_CHARSET: c_int = 2;
pub const FXFONT_THAI_CHARSET: c_int = 222;
pub const FXFONT_VIETNAMESE_CHARSET: c_int = 163;
pub const JSPLATFORM_ALERT_BUTTON_DEFAULT: c_int = 0;
pub const JSPLATFORM_ALERT_BUTTON_OK: c_int = 0;
pub const JSPLATFORM_ALERT_BUTTON_OKCANCEL: c_int = 1;
pub const JSPLATFORM_ALERT_BUTTON_YESNO: c_int = 2;
pub const JSPLATFORM_ALERT_BUTTON_YESNOCANCEL: c_int = 3;
pub const JSPLATFORM_ALERT_ICON_ASTERISK: c_int = 4;
pub const JSPLATFORM_ALERT_ICON_DEFAULT: c_int = 0;
pub const JSPLATFORM_ALERT_ICON_ERROR: c_int = 0;
pub const JSPLATFORM_ALERT_ICON_QUESTION: c_int = 2;
pub const JSPLATFORM_ALERT_ICON_STATUS: c_int = 3;
pub const JSPLATFORM_ALERT_ICON_WARNING: c_int = 1;
pub const JSPLATFORM_ALERT_RETURN_CANCEL: c_int = 2;
pub const JSPLATFORM_ALERT_RETURN_NO: c_int = 3;
pub const JSPLATFORM_ALERT_RETURN_OK: c_int = 1;
pub const JSPLATFORM_ALERT_RETURN_YES: c_int = 4;
pub const JSPLATFORM_BEEP_DEFAULT: c_int = 4;
pub const JSPLATFORM_BEEP_ERROR: c_int = 0;
pub const JSPLATFORM_BEEP_QUESTION: c_int = 2;
pub const JSPLATFORM_BEEP_STATUS: c_int = 3;
pub const JSPLATFORM_BEEP_WARNING: c_int = 1;
pub const PAGEMODE_FULLSCREEN: c_int = 3;
pub const PAGEMODE_UNKNOWN: c_int = -1;
pub const PAGEMODE_USEATTACHMENTS: c_int = 5;
pub const PAGEMODE_USENONE: c_int = 0;
pub const PAGEMODE_USEOC: c_int = 4;
pub const PAGEMODE_USEOUTLINES: c_int = 1;
pub const PAGEMODE_USETHUMBS: c_int = 2;
pub const PDFACTION_EMBEDDEDGOTO: c_int = 5;
pub const PDFACTION_GOTO: c_int = 1;
pub const PDFACTION_LAUNCH: c_int = 4;
pub const PDFACTION_REMOTEGOTO: c_int = 2;
pub const PDFACTION_UNSUPPORTED: c_int = 0;
pub const PDFACTION_URI: c_int = 3;
pub const PDFDEST_VIEW_FIT: c_int = 2;
pub const PDFDEST_VIEW_FITB: c_int = 6;
pub const PDFDEST_VIEW_FITBH: c_int = 7;
pub const PDFDEST_VIEW_FITBV: c_int = 8;
pub const PDFDEST_VIEW_FITH: c_int = 3;
pub const PDFDEST_VIEW_FITR: c_int = 5;
pub const PDFDEST_VIEW_FITV: c_int = 4;
pub const PDFDEST_VIEW_UNKNOWN_MODE: c_int = 0;
pub const PDFDEST_VIEW_XYZ: c_int = 1;
pub const PDF_DATA_AVAIL: c_int = 1;
pub const PDF_DATA_ERROR: c_int = -1;
pub const PDF_DATA_NOTAVAIL: c_int = 0;
pub const PDF_FORM_AVAIL: c_int = 1;
pub const PDF_FORM_ERROR: c_int = -1;
pub const PDF_FORM_NOTAVAIL: c_int = 0;
pub const PDF_FORM_NOTEXIST: c_int = 2;
pub const PDF_LINEARIZATION_UNKNOWN: c_int = -1;
pub const PDF_LINEARIZED: c_int = 1;
pub const PDF_NOT_LINEARIZED: c_int = 0;
pub const Simplex: c_int = 1;

// natively linked to pdfium's library; in WebAssembly pdfium is a module of its own, whose functions are imported (web)
#[cfg_attr(not(target_arch = "wasm32"), link(name = "pdfium"))]
#[cfg_attr(target_arch = "wasm32", link(wasm_import_module = "pdfium"))]
unsafe extern "C" {
    pub fn FPDF_InitLibraryWithConfig(a0: *mut FPDF_LIBRARY_CONFIG);
    pub fn FPDF_DestroyLibrary();
    pub fn FPDF_SetSystemFontInfo(a0: *mut FPDF_SYSFONTINFO);
    pub fn FPDF_LoadMemDocument64(a0: *mut c_void, a1: usize, a2: FPDF_BYTESTRING) -> FPDF_DOCUMENT;
    pub fn FPDF_GetPageCount(a0: FPDF_DOCUMENT) -> c_int;
    pub fn FPDF_DocumentHasValidCrossReferenceTable(a0: FPDF_DOCUMENT) -> FPDF_BOOL;
    pub fn FPDF_GetLastError() -> c_ulong;
    pub fn FPDF_CreateNewDocument() -> FPDF_DOCUMENT;
    pub fn FPDFPage_New(a0: FPDF_DOCUMENT, a1: c_int, a2: f64, a3: f64) -> FPDF_PAGE;
    pub fn FPDF_CloseDocument(a0: FPDF_DOCUMENT);
    pub fn FPDF_LoadPage(a0: FPDF_DOCUMENT, a1: c_int) -> FPDF_PAGE;
    pub fn FPDF_ClosePage(a0: FPDF_PAGE);
    pub fn FPDF_GetPageWidthF(a0: FPDF_PAGE) -> f32;
    pub fn FPDF_GetPageHeightF(a0: FPDF_PAGE) -> f32;
    pub fn FPDF_GetPageBoundingBox(a0: FPDF_PAGE, a1: *mut FS_RECTF) -> FPDF_BOOL;
    pub fn FPDF_PageToDevice(a0: FPDF_PAGE, a1: c_int, a2: c_int, a3: c_int, a4: c_int, a5: c_int, a6: f64, a7: f64, a8: *mut c_int, a9: *mut c_int) -> FPDF_BOOL;
    pub fn FPDF_RenderPageBitmap(a0: FPDF_BITMAP, a1: FPDF_PAGE, a2: c_int, a3: c_int, a4: c_int, a5: c_int, a6: c_int, a7: c_int);
    pub fn FPDF_RenderPageBitmapWithMatrix(a0: FPDF_BITMAP, a1: FPDF_PAGE, a2: *mut FS_MATRIX, a3: *mut FS_RECTF, a4: c_int);
    pub fn FPDFPage_GetRotation(a0: FPDF_PAGE) -> c_int;
    pub fn FPDFPage_SetMediaBox(a0: FPDF_PAGE, a1: f32, a2: f32, a3: f32, a4: f32);
    pub fn FPDFPage_TransFormWithClip(a0: FPDF_PAGE, a1: *const FS_MATRIX, a2: *const FS_RECTF) -> FPDF_BOOL;
    pub fn FPDFPage_Flatten(a0: FPDF_PAGE, a1: c_int) -> c_int;
    pub fn FPDFPage_CountObjects(a0: FPDF_PAGE) -> c_int;
    pub fn FPDFPage_GetObject(a0: FPDF_PAGE, a1: c_int) -> FPDF_PAGEOBJECT;
    pub fn FPDFPage_InsertObject(a0: FPDF_PAGE, a1: FPDF_PAGEOBJECT) -> FPDF_BOOL;
    pub fn FPDFPage_InsertObjectAtIndex(a0: FPDF_PAGE, a1: FPDF_PAGEOBJECT, a2: usize) -> FPDF_BOOL;
    pub fn FPDFPage_RemoveObject(a0: FPDF_PAGE, a1: FPDF_PAGEOBJECT) -> FPDF_BOOL;
    pub fn FPDFPage_GetAnnotCount(a0: FPDF_PAGE) -> c_int;
    pub fn FPDFPage_GetAnnot(a0: FPDF_PAGE, a1: c_int) -> FPDF_ANNOTATION;
    pub fn FPDFPage_CloseAnnot(a0: FPDF_ANNOTATION);
    pub fn FPDFAnnot_GetSubtype(a0: FPDF_ANNOTATION) -> FPDF_ANNOTATION_SUBTYPE;
    pub fn FPDFAnnot_GetFlags(a0: FPDF_ANNOTATION) -> c_int;
    pub fn FPDFAnnot_SetFlags(a0: FPDF_ANNOTATION, a1: c_int) -> FPDF_BOOL;
    pub fn FPDFAnnot_GetRect(a0: FPDF_ANNOTATION, a1: *mut FS_RECTF) -> FPDF_BOOL;
    pub fn FPDFAnnot_GetFormFieldType(a0: FPDF_FORMHANDLE, a1: FPDF_ANNOTATION) -> c_int;
    pub fn FPDFAnnot_GetFormFieldFlags(a0: FPDF_FORMHANDLE, a1: FPDF_ANNOTATION) -> c_int;
    pub fn FPDFAnnot_GetBorder(a0: FPDF_ANNOTATION, a1: *mut f32, a2: *mut f32, a3: *mut f32) -> FPDF_BOOL;
    pub fn FPDFAnnot_GetNumberValue(a0: FPDF_ANNOTATION, a1: FPDF_BYTESTRING, a2: *mut f32) -> FPDF_BOOL;
    pub fn FPDFAnnot_GetStringValue(a0: FPDF_ANNOTATION, a1: FPDF_BYTESTRING, a2: *mut FPDF_WCHAR, a3: c_ulong) -> c_ulong;
    pub fn FPDFDOC_InitFormFillEnvironment(a0: FPDF_DOCUMENT, a1: *mut c_void) -> FPDF_FORMHANDLE;
    pub fn FPDFDOC_ExitFormFillEnvironment(a0: FPDF_FORMHANDLE);
    pub fn FPDFText_LoadPage(a0: FPDF_PAGE) -> FPDF_TEXTPAGE;
    pub fn FPDFText_ClosePage(a0: FPDF_TEXTPAGE);
    pub fn FPDFText_CountChars(a0: FPDF_TEXTPAGE) -> c_int;
    pub fn FPDFText_GetUnicode(a0: FPDF_TEXTPAGE, a1: c_int) -> c_uint;
    pub fn FPDFText_IsGenerated(a0: FPDF_TEXTPAGE, a1: c_int) -> c_int;
    pub fn FPDFText_HasUnicodeMapError(a0: FPDF_TEXTPAGE, a1: c_int) -> c_int;
    pub fn FPDFText_GetCharBox(a0: FPDF_TEXTPAGE, a1: c_int, a2: *mut f64, a3: *mut f64, a4: *mut f64, a5: *mut f64) -> FPDF_BOOL;
    pub fn FPDFText_GetLooseCharBox(a0: FPDF_TEXTPAGE, a1: c_int, a2: *mut FS_RECTF) -> FPDF_BOOL;
    pub fn FPDFText_GetCharOrigin(a0: FPDF_TEXTPAGE, a1: c_int, a2: *mut f64, a3: *mut f64) -> FPDF_BOOL;
    pub fn FPDFText_GetMatrix(a0: FPDF_TEXTPAGE, a1: c_int, a2: *mut FS_MATRIX) -> FPDF_BOOL;
    pub fn FPDFText_GetFontSize(a0: FPDF_TEXTPAGE, a1: c_int) -> f64;
    pub fn FPDFText_GetFontInfo(a0: FPDF_TEXTPAGE, a1: c_int, a2: *mut c_void, a3: c_ulong, a4: *mut c_int) -> c_ulong;
    pub fn FPDFText_GetFontWeight(a0: FPDF_TEXTPAGE, a1: c_int) -> c_int;
    pub fn FPDFText_GetFillColor(a0: FPDF_TEXTPAGE, a1: c_int, a2: *mut c_uint, a3: *mut c_uint, a4: *mut c_uint, a5: *mut c_uint) -> FPDF_BOOL;
    pub fn FPDFText_GetTextObject(a0: FPDF_TEXTPAGE, a1: c_int) -> FPDF_PAGEOBJECT;
    pub fn FPDFText_GetText(a0: FPDF_TEXTPAGE, a1: c_int, a2: c_int, a3: *mut c_ushort) -> c_int;
    pub fn FPDFText_SetText(a0: FPDF_PAGEOBJECT, a1: FPDF_WIDESTRING) -> FPDF_BOOL;
    pub fn FPDFTextObj_GetFont(a0: FPDF_PAGEOBJECT) -> FPDF_FONT;
    pub fn FPDFTextObj_GetFontSize(a0: FPDF_PAGEOBJECT, a1: *mut f32) -> FPDF_BOOL;
    pub fn FPDFTextObj_GetTextRenderMode(a0: FPDF_PAGEOBJECT) -> FPDF_TEXT_RENDERMODE;
    pub fn FPDFTextObj_SetTextRenderMode(a0: FPDF_PAGEOBJECT, a1: FPDF_TEXT_RENDERMODE) -> FPDF_BOOL;
    pub fn FPDFFont_GetFontData(a0: FPDF_FONT, a1: *mut u8, a2: usize, a3: *mut usize) -> FPDF_BOOL;
    pub fn FPDFFont_GetBaseFontName(a0: FPDF_FONT, a1: *mut c_char, a2: usize) -> usize;
    pub fn FPDFFont_GetFamilyName(a0: FPDF_FONT, a1: *mut c_char, a2: usize) -> usize;
    pub fn FPDFFont_GetIsEmbedded(a0: FPDF_FONT) -> c_int;
    pub fn FPDFFont_GetGlyphWidth(a0: FPDF_FONT, a1: u32, a2: f32, a3: *mut f32) -> FPDF_BOOL;
    pub fn FPDFFont_GetWeight(a0: FPDF_FONT) -> c_int;
    pub fn FPDFFont_GetItalicAngle(a0: FPDF_FONT, a1: *mut c_int) -> FPDF_BOOL;
    pub fn FPDFFont_GetFlags(a0: FPDF_FONT) -> c_int;
    pub fn FPDFFont_GetAscent(a0: FPDF_FONT, a1: f32, a2: *mut f32) -> FPDF_BOOL;
    pub fn FPDFFont_GetDescent(a0: FPDF_FONT, a1: f32, a2: *mut f32) -> FPDF_BOOL;
    pub fn FPDFPageObj_GetType(a0: FPDF_PAGEOBJECT) -> c_int;
    pub fn FPDFPageObj_GetMatrix(a0: FPDF_PAGEOBJECT, a1: *mut FS_MATRIX) -> FPDF_BOOL;
    pub fn FPDFPageObj_SetMatrix(a0: FPDF_PAGEOBJECT, a1: *const FS_MATRIX) -> FPDF_BOOL;
    pub fn FPDFPageObj_GetBounds(a0: FPDF_PAGEOBJECT, a1: *mut f32, a2: *mut f32, a3: *mut f32, a4: *mut f32) -> FPDF_BOOL;
    pub fn FPDFPageObj_GetFillColor(a0: FPDF_PAGEOBJECT, a1: *mut c_uint, a2: *mut c_uint, a3: *mut c_uint, a4: *mut c_uint) -> FPDF_BOOL;
    pub fn FPDFPageObj_SetFillColor(a0: FPDF_PAGEOBJECT, a1: c_uint, a2: c_uint, a3: c_uint, a4: c_uint) -> FPDF_BOOL;
    pub fn FPDFPageObj_GetStrokeColor(a0: FPDF_PAGEOBJECT, a1: *mut c_uint, a2: *mut c_uint, a3: *mut c_uint, a4: *mut c_uint) -> FPDF_BOOL;
    pub fn FPDFPageObj_SetStrokeColor(a0: FPDF_PAGEOBJECT, a1: c_uint, a2: c_uint, a3: c_uint, a4: c_uint) -> FPDF_BOOL;
    pub fn FPDFPageObj_GetStrokeWidth(a0: FPDF_PAGEOBJECT, a1: *mut f32) -> FPDF_BOOL;
    pub fn FPDFPageObj_HasTransparency(a0: FPDF_PAGEOBJECT) -> FPDF_BOOL;
    pub fn FPDFPageObj_GetClipPath(a0: FPDF_PAGEOBJECT) -> FPDF_CLIPPATH;
    pub fn FPDFPageObj_Transform(a0: FPDF_PAGEOBJECT, a1: f64, a2: f64, a3: f64, a4: f64, a5: f64, a6: f64);
    pub fn FPDFPageObj_TransformClipPath(a0: FPDF_PAGEOBJECT, a1: f64, a2: f64, a3: f64, a4: f64, a5: f64, a6: f64);
    pub fn FPDFPageObj_NewTextObj(a0: FPDF_DOCUMENT, a1: FPDF_BYTESTRING, a2: f32) -> FPDF_PAGEOBJECT;
    pub fn FPDFPageObj_CreateTextObj(a0: FPDF_DOCUMENT, a1: FPDF_FONT, a2: f32) -> FPDF_PAGEOBJECT;
    pub fn FPDFPageObj_Destroy(a0: FPDF_PAGEOBJECT);
    pub fn FPDFPath_CountSegments(a0: FPDF_PAGEOBJECT) -> c_int;
    pub fn FPDFPath_GetPathSegment(a0: FPDF_PAGEOBJECT, a1: c_int) -> FPDF_PATHSEGMENT;
    pub fn FPDFPath_GetDrawMode(a0: FPDF_PAGEOBJECT, a1: *mut c_int, a2: *mut FPDF_BOOL) -> FPDF_BOOL;
    pub fn FPDFPathSegment_GetPoint(a0: FPDF_PATHSEGMENT, a1: *mut f32, a2: *mut f32) -> FPDF_BOOL;
    pub fn FPDFPathSegment_GetType(a0: FPDF_PATHSEGMENT) -> c_int;
    pub fn FPDFPathSegment_GetClose(a0: FPDF_PATHSEGMENT) -> FPDF_BOOL;
    pub fn FPDFClipPath_CountPaths(a0: FPDF_CLIPPATH) -> c_int;
    pub fn FPDFClipPath_CountPathSegments(a0: FPDF_CLIPPATH, a1: c_int) -> c_int;
    pub fn FPDFClipPath_GetPathSegment(a0: FPDF_CLIPPATH, a1: c_int, a2: c_int) -> FPDF_PATHSEGMENT;
    pub fn FPDFFormObj_CountObjects(a0: FPDF_PAGEOBJECT) -> c_int;
    pub fn FPDFFormObj_GetObject(a0: FPDF_PAGEOBJECT, a1: c_ulong) -> FPDF_PAGEOBJECT;
    pub fn FPDFImageObj_GetRenderedBitmap(a0: FPDF_DOCUMENT, a1: FPDF_PAGE, a2: FPDF_PAGEOBJECT) -> FPDF_BITMAP;
    pub fn FPDFImageObj_GetBitmap(a0: FPDF_PAGEOBJECT) -> FPDF_BITMAP;
    pub fn FPDFImageObj_GetImageDataRaw(a0: FPDF_PAGEOBJECT, a1: *mut c_void, a2: c_ulong) -> c_ulong;
    pub fn FPDFImageObj_GetImageFilterCount(a0: FPDF_PAGEOBJECT) -> c_int;
    pub fn FPDFImageObj_GetImageFilter(a0: FPDF_PAGEOBJECT, a1: c_int, a2: *mut c_void, a3: c_ulong) -> c_ulong;
    pub fn FPDFBitmap_Create(a0: c_int, a1: c_int, a2: c_int) -> FPDF_BITMAP;
    pub fn FPDFBitmap_CreateEx(a0: c_int, a1: c_int, a2: c_int, a3: *mut c_void, a4: c_int) -> FPDF_BITMAP;
    pub fn FPDFBitmap_Destroy(a0: FPDF_BITMAP);
    pub fn FPDFBitmap_FillRect(a0: FPDF_BITMAP, a1: c_int, a2: c_int, a3: c_int, a4: c_int, a5: FPDF_DWORD) -> FPDF_BOOL;
    pub fn FPDFBitmap_GetBuffer(a0: FPDF_BITMAP) -> *mut c_void;
    pub fn FPDFBitmap_GetWidth(a0: FPDF_BITMAP) -> c_int;
    pub fn FPDFBitmap_GetHeight(a0: FPDF_BITMAP) -> c_int;
    pub fn FPDFBitmap_GetStride(a0: FPDF_BITMAP) -> c_int;
    pub fn FPDFBitmap_GetFormat(a0: FPDF_BITMAP) -> c_int;
    pub fn FPDFBookmark_GetFirstChild(a0: FPDF_DOCUMENT, a1: FPDF_BOOKMARK) -> FPDF_BOOKMARK;
    pub fn FPDFBookmark_GetNextSibling(a0: FPDF_DOCUMENT, a1: FPDF_BOOKMARK) -> FPDF_BOOKMARK;
    pub fn FPDFBookmark_GetTitle(a0: FPDF_BOOKMARK, a1: *mut c_void, a2: c_ulong) -> c_ulong;
    pub fn FPDFBookmark_GetDest(a0: FPDF_DOCUMENT, a1: FPDF_BOOKMARK) -> FPDF_DEST;
    pub fn FPDFBookmark_GetAction(a0: FPDF_BOOKMARK) -> FPDF_ACTION;
    pub fn FPDFLink_Enumerate(a0: FPDF_PAGE, a1: *mut c_int, a2: *mut FPDF_LINK) -> FPDF_BOOL;
    pub fn FPDFLink_GetAnnotRect(a0: FPDF_LINK, a1: *mut FS_RECTF) -> FPDF_BOOL;
    pub fn FPDFLink_GetAction(a0: FPDF_LINK) -> FPDF_ACTION;
    pub fn FPDFLink_GetDest(a0: FPDF_DOCUMENT, a1: FPDF_LINK) -> FPDF_DEST;
    pub fn FPDFDest_GetDestPageIndex(a0: FPDF_DOCUMENT, a1: FPDF_DEST) -> c_int;
    pub fn FPDFAction_GetType(a0: FPDF_ACTION) -> c_ulong;
    pub fn FPDFAction_GetURIPath(a0: FPDF_DOCUMENT, a1: FPDF_ACTION, a2: *mut c_void, a3: c_ulong) -> c_ulong;
    pub fn FPDFAction_GetFilePath(a0: FPDF_ACTION, a1: *mut c_void, a2: c_ulong) -> c_ulong;
    pub fn FPDFAction_GetDest(a0: FPDF_DOCUMENT, a1: FPDF_ACTION) -> FPDF_DEST;
    pub fn FPDF_GetMetaText(a0: FPDF_DOCUMENT, a1: FPDF_BYTESTRING, a2: *mut c_void, a3: c_ulong) -> c_ulong;
    pub fn FPDFCatalog_GetLanguage(a0: FPDF_DOCUMENT, a1: *mut c_void, a2: c_ulong) -> c_ulong;
    pub fn FPDF_StructTree_GetForPage(a0: FPDF_PAGE) -> FPDF_STRUCTTREE;
    pub fn FPDF_StructTree_Close(a0: FPDF_STRUCTTREE);
    pub fn FPDF_StructTree_CountChildren(a0: FPDF_STRUCTTREE) -> c_int;
    pub fn FPDF_StructTree_GetChildAtIndex(a0: FPDF_STRUCTTREE, a1: c_int) -> FPDF_STRUCTELEMENT;
    pub fn FPDF_StructElement_GetType(a0: FPDF_STRUCTELEMENT, a1: *mut c_void, a2: c_ulong) -> c_ulong;
    pub fn FPDF_StructElement_CountChildren(a0: FPDF_STRUCTELEMENT) -> c_int;
    pub fn FPDF_StructElement_GetChildAtIndex(a0: FPDF_STRUCTELEMENT, a1: c_int) -> FPDF_STRUCTELEMENT;
    pub fn FPDF_StructElement_GetChildMarkedContentID(a0: FPDF_STRUCTELEMENT, a1: c_int) -> c_int;
    pub fn FPDFPageObj_GetMarkedContentID(a0: FPDF_PAGEOBJECT) -> c_int;
}
