package rfix.filesystem
{
   import rfix.Store;

   // Stand-in for AIR's flash.filesystem.File (only what the game uses).
   public class File
   {
      private var _root:String;
      private var _path:String;

      public function File(path:String = null)
      {
         super();
         _root = "app";
         _path = path == null ? "" : path;
      }

      private static function make(root:String, path:String) : File
      {
         var f:File = new File(path);
         f._root = root;
         return f;
      }

      public static function get applicationDirectory() : File
      {
         return make("app", "");
      }

      public static function get applicationStorageDirectory() : File
      {
         return make("store", "");
      }

      public function resolvePath(p:String) : File
      {
         p = p.replace(/\\/g, "/");
         return make(_root, _path == "" ? p : _path + "/" + p);
      }

      public function get rfixKey() : String
      {
         return _root + "/" + _path;
      }

      public function get exists() : Boolean
      {
         if(_path == "") return true;
         return Store.exists(rfixKey);
      }

      public function get isDirectory() : Boolean
      {
         return _path == "";
      }

      public function get name() : String
      {
         var i:int = _path.lastIndexOf("/");
         return i < 0 ? _path : _path.substr(i + 1);
      }

      // Relative URL, resolved by the player against the main SWF's folder.
      public function get url() : String
      {
         return _path;
      }

      public function get nativePath() : String
      {
         return (_root == "app" ? "app:/" : "app-storage:/") + _path;
      }

      public function deleteFile() : void
      {
         Store.remove(rfixKey);
      }

      public function moveTo(dest:File, overwrite:Boolean = false) : void
      {
         var data:* = Store.read(rfixKey);
         if(data == null) return;
         Store.write(dest.rfixKey, data);
         Store.remove(rfixKey);
      }

      public function copyTo(dest:File, overwrite:Boolean = false) : void
      {
         var data:* = Store.read(rfixKey);
         if(data != null) Store.write(dest.rfixKey, data);
      }
   }
}
