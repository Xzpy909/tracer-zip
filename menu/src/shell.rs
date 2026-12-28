//! The part that talks to Windows.

use crate::entries::{Entry, entries};
use std::cell::RefCell;
use std::ffi::{OsString, c_void};
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_NOTIMPL, HMODULE,
    S_FALSE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, HBITMAP, SelectObject,
};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IClassFactory, IClassFactory_Impl, IDataObject, TYMED_HGLOBAL,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Ole::{CF_HDROP, ReleaseStgMedium};
use windows::Win32::System::Registry::HKEY;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    CMF_DEFAULTONLY, CMINVOKECOMMANDINFO, DragQueryFileW, ExtractIconExW, HDROP, IContextMenu,
    IContextMenu_Impl, IShellExtInit, IShellExtInit_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DI_NORMAL, DestroyIcon, DestroyMenu, DrawIconEx, GetSystemMetrics, HICON,
    HMENU, InsertMenuItemW, MENUITEMINFOW, MFT_SEPARATOR, MIIM_BITMAP, MIIM_FTYPE, MIIM_ID,
    MIIM_STRING, MIIM_SUBMENU, SM_CXSMICON,
};
use windows::core::{
    BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, PSTR, PWSTR, Ref, Result, implement,
};

/// Nothing that goes wrong here may end the Explorer.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(E_FAIL.into()))
}

#[implement(IShellExtInit, IContextMenu)]
#[derive(Default)]
struct Menu {
    paths: RefCell<Vec<PathBuf>>,
    /// The command of each entry, in the order of their numbers.
    commands: RefCell<Vec<&'static str>>,
}

impl IShellExtInit_Impl for Menu_Impl {
    fn Initialize(
        &self,
        _folder: *const ITEMIDLIST,
        data: Ref<IDataObject>,
        _class: HKEY,
    ) -> Result<()> {
        guarded(|| {
            *self.paths.borrow_mut() = selected(data.ok()?)?;
            Ok(())
        })
    }
}

/// The paths of what is selected.
fn selected(data: &IDataObject) -> Result<Vec<PathBuf>> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: the format is valid, and the medium is released after its last use.
    unsafe {
        let mut medium = data.GetData(&format)?;
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let paths = (0..count).map(|i| {
            let mut name = vec![0; DragQueryFileW(drop, i, None) as usize + 1];
            let len = DragQueryFileW(drop, i, Some(&mut name)) as usize;
            PathBuf::from(OsString::from_wide(&name[..len]))
        });
        let paths: Vec<_> = paths.collect();
        ReleaseStgMedium(&mut medium);
        Ok(paths)
    }
}

impl IContextMenu_Impl for Menu_Impl {
    fn QueryContextMenu(&self, menu: HMENU, at: u32, first: u32, last: u32, flags: u32) -> HRESULT {
        let added = guarded(|| {
            let paths = self.paths.borrow();
            if flags & CMF_DEFAULTONLY != 0 || paths.is_empty() {
                return Ok(0);
            }
            let entries = entries(&paths);
            let mut commands = Vec::new();
            let count = numbers(&entries);
            // The entry for the menu itself needs a number too.
            if last < first || last - first < count {
                return Ok(0);
            }
            // SAFETY: if the menu cannot be added to the other one, it is destroyed here.
            unsafe {
                let own = build(&entries, first, &mut commands)?;
                let mut text = wide("Tracer Zip");
                let mut item = MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_STRING | MIIM_SUBMENU | MIIM_ID,
                    wID: first + count,
                    hSubMenu: own,
                    dwTypeData: PWSTR(text.as_mut_ptr()),
                    ..Default::default()
                };
                if let Some(picture) = picture() {
                    item.fMask |= MIIM_BITMAP;
                    item.hbmpItem = picture;
                }
                if let Err(e) = InsertMenuItemW(menu, at, true, &item) {
                    let _ = DestroyMenu(own);
                    return Err(e);
                }
            }
            *self.commands.borrow_mut() = commands;
            Ok(count + 1)
        });
        match added {
            // Windows wants the number of the last entry plus one.
            Ok(count) => HRESULT(count as i32),
            Err(e) => e.code(),
        }
    }

    fn InvokeCommand(&self, info: *const CMINVOKECOMMANDINFO) -> Result<()> {
        guarded(|| {
            // SAFETY: Windows gives a valid pointer. A number instead of a name is below 65536.
            let verb = unsafe { info.as_ref() }.ok_or(E_INVALIDARG)?.lpVerb.0 as usize;
            let command = *self.commands.borrow().get(verb).ok_or(E_INVALIDARG)?;
            start(command, &self.paths.borrow()).map_err(|_| E_FAIL.into())
        })
    }

    fn GetCommandString(&self, _: usize, _: u32, _: *const u32, _: PSTR, _: u32) -> Result<()> {
        // These are names for scripts and help texts, which there are none of.
        Err(E_NOTIMPL.into())
    }
}

/// How many entries need a number.
fn numbers(entries: &[Entry]) -> u32 {
    let numbers = entries.iter().map(|e| match e {
        Entry::Item(..) => 1,
        Entry::Menu(_, entries) => numbers(entries),
        Entry::Line => 0,
    });
    numbers.sum()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Makes a menu. Its entries have the numbers from `first` on.
///
/// # Safety
/// Someone has to destroy the menu, which adding it to another one does too.
unsafe fn build(entries: &[Entry], first: u32, commands: &mut Vec<&'static str>) -> Result<HMENU> {
    // SAFETY: everything that is passed on lives until the end of the calls.
    unsafe {
        let menu = CreatePopupMenu()?;
        for (at, entry) in entries.iter().enumerate() {
            let mut item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                ..Default::default()
            };
            let mut text;
            match entry {
                Entry::Item(name, command) => {
                    text = wide(name);
                    item.fMask = MIIM_STRING | MIIM_ID;
                    item.wID = first + commands.len() as u32;
                    item.dwTypeData = PWSTR(text.as_mut_ptr());
                    commands.push(command);
                }
                Entry::Menu(name, entries) => {
                    text = wide(name);
                    item.fMask = MIIM_STRING | MIIM_SUBMENU;
                    item.hSubMenu = build(entries, first, commands)?;
                    item.dwTypeData = PWSTR(text.as_mut_ptr());
                }
                Entry::Line => {
                    item.fMask = MIIM_FTYPE;
                    item.fType = MFT_SEPARATOR;
                }
            }
            InsertMenuItemW(menu, at as u32, true, &item)?;
        }
        Ok(menu)
    }
}

/// The program, which is in the same folder as this library.
fn program() -> Option<PathBuf> {
    let mut module = HMODULE::default();
    let mut name = vec![0; 1 << 15];
    // SAFETY: the address is in this library, and the name has a length.
    let len = unsafe {
        let flags =
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
        let address = PCWSTR(program as *const u16);
        GetModuleHandleExW(flags, address, &mut module).ok()?;
        GetModuleFileNameW(Some(module), &mut name) as usize
    };
    let library = PathBuf::from(OsString::from_wide(&name[..len]));
    Some(library.with_file_name("tracer-zip.exe"))
}

fn start(command: &str, paths: &[PathBuf]) -> std::io::Result<()> {
    let program = program().ok_or(std::io::ErrorKind::NotFound)?;
    if command.is_empty() {
        Command::new(program).args(paths.first()).spawn()?;
        return Ok(());
    }
    let mut child = Command::new(program)
        .args([command, "--from-stdin"])
        .stdin(Stdio::piped())
        .spawn()?;
    let paths = paths.iter().flat_map(|p| wide_path(p));
    let data: Vec<u8> = paths.flat_map(u16::to_le_bytes).collect();
    if let Some(mut input) = child.stdin.take() {
        // The program can take a moment to start, and the Explorer should not wait for it.
        std::thread::Builder::new().spawn(move || {
            let _ = input.write_all(&data);
        })?;
    }
    Ok(())
}

fn wide_path(path: &Path) -> impl Iterator<Item = u16> {
    path.as_os_str().encode_wide().chain([0])
}

/// The logo, in the size for menus. It is made once, and stays as long as the library.
fn picture() -> Option<HBITMAP> {
    static PICTURE: OnceLock<Option<isize>> = OnceLock::new();
    let picture = PICTURE.get_or_init(|| draw().map(|p| p.0 as isize));
    picture.map(|p| HBITMAP(p as *mut c_void))
}

fn draw() -> Option<HBITMAP> {
    let program = program()?;
    let name: Vec<u16> = wide_path(&program).collect();
    // SAFETY: all handles are checked, and given back except for the picture.
    unsafe {
        let mut logo = HICON::default();
        ExtractIconExW(PCWSTR(name.as_ptr()), 0, None, Some(&mut logo), 1);
        if logo.is_invalid() {
            return None;
        }
        let size = GetSystemMetrics(SM_CXSMICON);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                // The first line is the top one.
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let context = CreateCompatibleDC(None);
        let mut pixels = std::ptr::null_mut();
        let picture = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut pixels, None, 0).ok();
        if let Some(picture) = picture {
            let before = SelectObject(context, picture.into());
            let _ = DrawIconEx(context, 0, 0, logo, size, size, 0, None, DI_NORMAL);
            SelectObject(context, before);
        }
        let _ = DeleteDC(context);
        let _ = DestroyIcon(logo);
        picture
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        id: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let menu: IUnknown = Menu::default().into();
        // SAFETY: Windows gives valid pointers.
        unsafe { menu.query(id, object).ok() }
    }

    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Windows asks here for what makes the menus.
///
/// # Safety
/// The pointers have to be valid, as COM says.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    id: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: as above.
    unsafe {
        if class.is_null() || *class != GUID::from_u128(crate::ID) {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let factory: IUnknown = Factory.into();
        factory.query(id, object)
    }
}

/// It always stays, because its threads can still be writing.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}
