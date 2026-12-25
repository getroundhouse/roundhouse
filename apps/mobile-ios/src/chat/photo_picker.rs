//! The system camera and the private Photos picker. Only the camera needs a permission prompt.

use block2::RcBlock;
use gpui_kit::{Image, ImageFormat};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send};
use objc2_av_foundation::{AVCaptureDevice, AVMediaTypeVideo};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSItemProvider, NSObject, NSObjectProtocol, ns_string};
use objc2_ui_kit::{
    UIAdaptivePresentationControllerDelegate, UIApplication, UIImage, UIImagePickerController,
    UIImagePickerControllerDelegate, UIImagePickerControllerInfoKey, UIImagePickerControllerOriginalImage,
    UIImagePickerControllerSourceType, UIModalPresentationStyle, UINavigationControllerDelegate,
    UIPresentationController, UIViewController, UIWindowScene,
};

use super::photos::PhotoSource;

const UNAVAILABLE: &str = "Couldn’t open the photo picker. Try again.";
const UNREADABLE: &str = "Couldn’t load the photo. Try again.";

// objc2-photos-ui 0.3.2 only has PHPickerViewController on macOS.
#[link(name = "PhotosUI", kind = "framework")]
unsafe extern "C" {}

enum Selection {
    Cancelled,
    Camera(Option<Image>),
    Library(Vec<Retained<NSItemProvider>>),
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "RoundhousePhotoPickerDelegate"]
    #[ivars = flume::Sender<Selection>]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl UINavigationControllerDelegate for Delegate {}

    // Swiping the sheet down dismisses it without calling the photo picker's own delegate.
    unsafe impl UIAdaptivePresentationControllerDelegate for Delegate {
        #[unsafe(method(presentationControllerDidDismiss:))]
        fn dismissed(&self, _: &UIPresentationController) {
            let _ = self.ivars().try_send(Selection::Cancelled);
        }
    }

    unsafe impl UIImagePickerControllerDelegate for Delegate {
        #[unsafe(method(imagePickerController:didFinishPickingMediaWithInfo:))]
        fn captured(&self, _: &UIImagePickerController, info: &NSDictionary<UIImagePickerControllerInfoKey, AnyObject>) {
            // SAFETY: UIKit's constant key for the unedited photo, set when the framework loads.
            let key = unsafe { UIImagePickerControllerOriginalImage };
            let image = info.objectForKey(key)
                .and_then(|value| value.downcast::<UIImage>().ok())
                .and_then(|photo| photo.jpeg_representation(0.9))
                .map(|data| Image::from_bytes(ImageFormat::Jpeg, data.to_vec()));
            let _ = self.ivars().try_send(Selection::Camera(image));
        }

        #[unsafe(method(imagePickerControllerDidCancel:))]
        fn cancelled(&self, _: &UIImagePickerController) {
            let _ = self.ivars().try_send(Selection::Cancelled);
        }
    }

    impl Delegate {
        #[unsafe(method(picker:didFinishPicking:))]
        fn selected(&self, _: &UIViewController, results: &NSArray<NSObject>) {
            let providers = results.iter().map(|result| {
                // SAFETY: PHPickerViewControllerDelegate supplies PHPickerResults, each with an NSItemProvider.
                unsafe { msg_send![&*result, itemProvider] }
            }).collect();
            let _ = self.ivars().try_send(Selection::Library(providers));
        }
    }
);

/// `UIKit` keeps the picker on screen even if the chat that opened it closes.
struct Presented(Retained<UIViewController>);

impl Drop for Presented {
    fn drop(&mut self) {
        self.0.dismissViewControllerAnimated_completion(true, None);
    }
}

pub(super) async fn pick(source: PhotoSource, limit: usize) -> Result<Vec<Image>, &'static str> {
    let main = MainThreadMarker::new().ok_or(UNAVAILABLE)?;
    let (send, receive) = flume::bounded(1);
    let allocated = Delegate::alloc(main).set_ivars(send);
    // SAFETY: Delegate inherits NSObject's default initializer and its ivars are set.
    let delegate: Retained<Delegate> = unsafe { msg_send![super(allocated), init] };
    let picker = match source {
        PhotoSource::Camera => camera(&delegate, main).await?,
        PhotoSource::Library => library(&delegate, limit)?,
    };
    let root = UIApplication::sharedApplication(main)
        .connectedScenes()
        .iter()
        .find_map(|scene| scene.downcast_ref::<UIWindowScene>()?.keyWindow()?.rootViewController())
        .filter(|view| view.presentedViewController().is_none())
        .ok_or(UNAVAILABLE)?;
    root.presentViewController_animated_completion(&picker, true, None);
    if let Some(presentation) = picker.presentationController() {
        // SAFETY: the delegate implements the presentation protocol and stays alive through dismissal.
        unsafe { presentation.setDelegate(Some(ProtocolObject::from_ref(&*delegate))) };
    }
    let presented = Presented(picker);
    // Both pickers hold their delegate weakly. Keep it alive until the user chooses or cancels.
    let selection = receive.recv_async().await;
    drop(presented);
    drop(delegate);
    match selection.map_err(|_| UNAVAILABLE)? {
        Selection::Cancelled => Ok(Vec::new()),
        Selection::Camera(photo) => Ok(vec![photo.ok_or(UNREADABLE)?]),
        Selection::Library(providers) => {
            // One at a time keeps the selection order and only decodes one full-size HEIC at once.
            let mut photos = Vec::with_capacity(providers.len());
            for provider in providers {
                photos.push(load(&provider).await.ok_or(UNREADABLE)?);
            }
            Ok(photos)
        }
    }
}

fn library(delegate: &Delegate, limit: usize) -> Result<Retained<UIViewController>, &'static str> {
    let limit = isize::try_from(limit).map_err(|_| UNAVAILABLE)?;
    // SAFETY: These are the public PhotosUI selectors. PHPickerConfiguration takes an NSInteger limit and
    // selection mode (1 is PHPickerConfigurationSelectionOrdered). The delegate implements picker:didFinishPicking:.
    unsafe {
        let config: Retained<NSObject> = msg_send![class!(PHPickerConfiguration), new];
        let images: Retained<NSObject> = msg_send![class!(PHPickerFilter), imagesFilter];
        let _: () = msg_send![&*config, setFilter: &*images];
        let _: () = msg_send![&*config, setSelection: 1_isize];
        let _: () = msg_send![&*config, setSelectionLimit: limit];
        let allocated: objc2::rc::Allocated<UIViewController> = msg_send![class!(PHPickerViewController), alloc];
        let picker: Retained<UIViewController> = msg_send![allocated, initWithConfiguration: &*config];
        let _: () = msg_send![&*picker, setDelegate: delegate];
        Ok(picker)
    }
}

async fn load(provider: &NSItemProvider) -> Option<Image> {
    let (send, receive) = flume::bounded(1);
    let loaded = RcBlock::new(move |data: *mut NSData, _: *mut NSError| {
        // SAFETY: the provider keeps any non-null NSData alive for this callback.
        let image = unsafe { data.as_ref() }.and_then(gpui_platform_ios::ios::image_from_data);
        let _ = send.try_send(image);
    });
    // SAFETY: the provider copies this block, which only captures a thread-safe sender.
    unsafe { provider.loadDataRepresentationForTypeIdentifier_completionHandler(ns_string!("public.image"), &loaded) };
    receive.recv_async().await.ok().flatten()
}

async fn camera(delegate: &Delegate, main: MainThreadMarker) -> Result<Retained<UIViewController>, &'static str> {
    let source = UIImagePickerControllerSourceType::Camera;
    if !UIImagePickerController::isSourceTypeAvailable(source, main) {
        return Err("The camera is unavailable on this device.");
    }
    let (send, receive) = flume::bounded(1);
    let answered = RcBlock::new(move |granted: Bool| {
        let _ = send.try_send(granted.as_bool());
    });
    // SAFETY: AVFoundation defines this constant and keeps the block, which captures only a thread-safe sender.
    unsafe {
        let video = AVMediaTypeVideo.ok_or("The camera is unavailable on this device.")?;
        AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &answered);
    }
    if !matches!(receive.recv_async().await, Ok(true)) {
        return Err("Allow camera access for Roundhouse in Settings to take a photo.");
    }
    let picker = UIImagePickerController::new(main);
    picker.setSourceType(source);
    picker.setModalPresentationStyle(UIModalPresentationStyle::FullScreen);
    // SAFETY: Delegate implements both UIImagePickerControllerDelegate and UINavigationControllerDelegate.
    unsafe { picker.setDelegate(Some(delegate)) };
    Ok(picker.into_super().into_super())
}
