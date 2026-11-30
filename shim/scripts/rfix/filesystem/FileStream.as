package rfix.filesystem
{
   import flash.errors.IOError;
   import flash.events.EventDispatcher;
   import flash.utils.ByteArray;
   import rfix.Store;

   // Stand-in for AIR's flash.filesystem.FileStream, synchronous, backed by rfix.Store.
   public class FileStream extends EventDispatcher
   {
      private var _key:String = null;
      private var _mode:String = null;
      private var _buf:ByteArray = null;

      public function FileStream()
      {
         super();
      }

      public function open(file:File, mode:String) : void
      {
         _key = file.rfixKey;
         _mode = mode;
         var existing:ByteArray = Store.read(_key);
         if(mode == FileMode.READ)
         {
            if(existing == null) throw new IOError("Error #3003: File or directory does not exist.");
            _buf = existing;
            _buf.position = 0;
         }
         else if(mode == FileMode.WRITE || existing == null)
         {
            _buf = new ByteArray();
         }
         else
         {
            _buf = existing;
            _buf.position = mode == FileMode.APPEND ? _buf.length : 0;
         }
      }

      private function commit() : void
      {
         if(_buf != null && _mode != FileMode.READ) Store.write(_key, _buf);
      }

      public function close() : void
      {
         commit();
         _buf = null;
      }

      public function get bytesAvailable() : uint
      {
         return _buf == null ? 0 : _buf.bytesAvailable;
      }

      public function get position() : Number
      {
         return _buf == null ? 0 : _buf.position;
      }

      public function set position(v:Number) : void
      {
         if(_buf != null) _buf.position = v;
      }

      public function readBytes(bytes:ByteArray, offset:uint = 0, length:uint = 0) : void
      {
         _buf.readBytes(bytes, offset, length);
      }

      public function readUTFBytes(length:uint) : String
      {
         return _buf.readUTFBytes(length);
      }

      public function readUTF() : String
      {
         return _buf.readUTF();
      }

      public function readMultiByte(length:uint, charSet:String) : String
      {
         return _buf.readMultiByte(length, charSet);
      }

      public function writeBytes(bytes:ByteArray, offset:uint = 0, length:uint = 0) : void
      {
         _buf.writeBytes(bytes, offset, length);
         commit();
      }

      public function writeUTFBytes(value:String) : void
      {
         _buf.writeUTFBytes(value);
         commit();
      }

      public function writeUTF(value:String) : void
      {
         _buf.writeUTF(value);
         commit();
      }
   }
}
